//! Keyframe authoring overlay on the existing TimelineGeometry and TimelineView.
//! Applications own their sorted key arrays, undo history and property values.
use crate::timeline::TimelineGeometry;
use ui_core::{CornerRadius, Ease, FrameRate, MotionKey, MotionTrack, Rect, Stroke, Vec2};
use ui_platform::{Key, PointerButton};
use ui_render::{CommandBuffer, DrawCommand};
use ui_themes::ThemePalette;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuthorKey {
    pub frame: u32,
    pub value: f32,
    pub ease: Ease,
}
/// Validate once after loading or external edits. Widget edits maintain ordering.
pub fn validate_author_keys(keys: &[AuthorKey], last_frame: u32) -> bool {
    keys.iter()
        .all(|k| k.value.is_finite() && k.frame <= last_frame)
        && keys.windows(2).all(|w| w[0].frame < w[1].frame)
}
/// Reuse caller scratch when compiling authored frame keys for MotionTrack.
pub fn compile_author_keys<'a>(
    keys: &[AuthorKey],
    rate: FrameRate,
    scratch: &'a mut Vec<MotionKey>,
) -> Result<MotionTrack<'a>, ui_core::TrackError> {
    scratch.clear();
    scratch.extend(keys.iter().map(|k| MotionKey {
        seconds: rate.seconds(k.frame as u64),
        value: k.value,
        ease: k.ease,
    }));
    MotionTrack::new(scratch)
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyframeEdit {
    pub index: usize,
    pub before: AuthorKey,
    pub after: AuthorKey,
}
impl KeyframeEdit {
    pub fn undo(self, keys: &mut [AuthorKey]) -> bool {
        self.apply(keys, self.after, self.before)
    }
    pub fn redo(self, keys: &mut [AuthorKey]) -> bool {
        self.apply(keys, self.before, self.after)
    }
    fn apply(self, keys: &mut [AuthorKey], expect: AuthorKey, value: AuthorKey) -> bool {
        if keys.get(self.index) != Some(&expect) || !value.value.is_finite() {
            return false;
        }
        if self.index > 0 && keys[self.index - 1].frame >= value.frame {
            return false;
        }
        if keys
            .get(self.index + 1)
            .is_some_and(|k| k.frame <= value.frame)
        {
            return false;
        }
        keys[self.index] = value;
        true
    }
}
#[derive(Debug, Clone, Copy)]
struct Drag {
    edit: KeyframeEdit,
    geometry: TimelineGeometry,
    grab: f64,
}
#[derive(Debug, Default)]
pub struct KeyframeEditor {
    selected: Option<usize>,
    drag: Option<Drag>,
}
impl KeyframeEditor {
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn clear_selection(&mut self) -> bool {
        if self.drag.is_some() {
            false
        } else {
            self.selected = None;
            true
        }
    }
    fn at_x(g: &TimelineGeometry, x: f32) -> Option<f64> {
        if !x.is_finite() || g.lane.width() <= 0.0 {
            return None;
        }
        Some(
            g.view.start_frame
                + ((x - g.lane.min.x) / g.lane.width()) as f64 * g.view.visible_frames,
        )
    }
    fn visible(keys: &[AuthorKey], g: &TimelineGeometry) -> std::ops::Range<usize> {
        let first = keys.partition_point(|k| (k.frame as f64) < g.view.start_frame);
        let last = keys
            .partition_point(|k| (k.frame as f64) <= g.view.start_frame + g.view.visible_frames);
        first..last
    }
    /// Uses a binary search, even if the visible track contains many keys.
    pub fn pick(
        &self,
        keys: &[AuthorKey],
        g: &TimelineGeometry,
        track: usize,
        pos: Vec2,
    ) -> Option<usize> {
        let row = g.row(track)?;
        if !g.lane.contains(pos) || !row.contains(pos) || (pos.y - row.center().y).abs() > 8. {
            return None;
        }
        let f = Self::at_x(g, pos.x)?;
        let range = Self::visible(keys, g);
        let i = keys.partition_point(|k| (k.frame as f64) < f);
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter(|i| range.contains(i))
            .filter_map(|i| {
                let d = (g.frame_x(keys[i].frame as f64) - pos.x).abs();
                (d <= 7.).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
    pub fn pointer_down(
        &mut self,
        keys: &[AuthorKey],
        g: TimelineGeometry,
        track: usize,
        pos: Vec2,
        button: PointerButton,
    ) -> bool {
        if self.drag.is_some() || button != PointerButton::Primary {
            return false;
        }
        let Some(i) = self.pick(keys, &g, track, pos) else {
            self.selected = None;
            return false;
        };
        let Some(f) = Self::at_x(&g, pos.x) else {
            return false;
        };
        let k = keys[i];
        self.selected = Some(i);
        self.drag = Some(Drag {
            edit: KeyframeEdit {
                index: i,
                before: k,
                after: k,
            },
            geometry: g,
            grab: f - k.frame as f64,
        });
        true
    }
    fn clamp_frame(keys: &[AuthorKey], i: usize, frame: f64, last_frame: u32) -> Option<u32> {
        let min = if i == 0 {
            0
        } else {
            keys.get(i - 1)?.frame.checked_add(1)?
        };
        let max = keys
            .get(i + 1)
            .map_or(Some(last_frame), |k| k.frame.checked_sub(1))?
            .min(last_frame);
        if min > max || !frame.is_finite() {
            return None;
        }
        Some(frame.round().clamp(min as f64, max as f64) as u32)
    }
    pub fn pointer_move(&mut self, keys: &mut [AuthorKey], pos: Vec2, last_frame: u32) -> bool {
        let Some(d) = self.drag.as_mut() else {
            return false;
        };
        let i = d.edit.index;
        if keys.get(i) != Some(&d.edit.after) {
            self.drag = None;
            return false;
        }
        let Some(f) = Self::at_x(&d.geometry, pos.x) else {
            return false;
        };
        let Some(frame) = Self::clamp_frame(keys, i, f - d.grab, last_frame) else {
            return false;
        };
        if keys[i].frame == frame {
            return false;
        }
        keys[i].frame = frame;
        d.edit.after = keys[i];
        true
    }
    pub fn pointer_up(
        &mut self,
        keys: &[AuthorKey],
        button: PointerButton,
    ) -> Option<KeyframeEdit> {
        if button != PointerButton::Primary {
            return None;
        }
        let d = self.drag.take()?;
        (d.edit.before != d.edit.after && keys.get(d.edit.index) == Some(&d.edit.after))
            .then_some(d.edit)
    }
    pub fn cancel(&mut self, keys: &mut [AuthorKey]) -> bool {
        self.drag.take().is_some_and(|d| d.edit.undo(keys))
    }
    pub fn select_next(&mut self, keys: &[AuthorKey], backwards: bool) -> Option<usize> {
        if self.drag.is_some() {
            return self.selected;
        }
        if keys.is_empty() {
            self.selected = None;
            return None;
        }
        self.selected = Some(match self.selected.filter(|&i| i < keys.len()) {
            Some(i) if backwards => (i + keys.len() - 1) % keys.len(),
            Some(i) => (i + 1) % keys.len(),
            None if backwards => keys.len() - 1,
            None => 0,
        });
        self.selected
    }
    pub fn nudge(
        &mut self,
        keys: &mut [AuthorKey],
        key: &Key,
        step: u32,
        last_frame: u32,
    ) -> Option<KeyframeEdit> {
        if self.drag.is_some() {
            return None;
        }
        let i = self.selected?;
        let before = *keys.get(i)?;
        let delta = match key {
            Key::ArrowLeft => -(step as f64),
            Key::ArrowRight => step as f64,
            _ => return None,
        };
        let frame = Self::clamp_frame(keys, i, before.frame as f64 + delta, last_frame)?;
        self.set(keys, AuthorKey { frame, ..before })
    }
    pub fn set_value_ease(
        &mut self,
        keys: &mut [AuthorKey],
        value: f32,
        ease: Ease,
    ) -> Option<KeyframeEdit> {
        let before = *keys.get(self.selected?)?;
        self.set(
            keys,
            AuthorKey {
                value,
                ease,
                ..before
            },
        )
    }
    fn set(&self, keys: &mut [AuthorKey], after: AuthorKey) -> Option<KeyframeEdit> {
        if self.drag.is_some() {
            return None;
        }
        let i = self.selected?;
        let before = *keys.get(i)?;
        let e = KeyframeEdit {
            index: i,
            before,
            after,
        };
        (before != after && e.redo(keys)).then_some(e)
    }
    /// Ruler scrub using the same mapping as the existing timeline.
    pub fn scrub(g: &TimelineGeometry, pos: Vec2, last_frame: u32) -> Option<u32> {
        g.frame_at(pos)
            .map(|f| f.round().clamp(0., last_frame as f64) as u32)
    }
    /// Render only visible keys, capped at roughly one marker per logical pixel.
    /// Dense markers aggregate by skipping subpixel duplicates; selected key drawn last.
    pub fn render(
        &self,
        cmd: &mut CommandBuffer,
        keys: &[AuthorKey],
        g: &TimelineGeometry,
        track: usize,
        theme: &ThemePalette,
    ) {
        let Some(row) = g.row(track) else {
            return;
        };
        let Some(clip) = row.intersect(g.lane) else {
            return;
        };
        cmd.push(DrawCommand::ClipPush { rect: clip });
        let range = Self::visible(keys, g);
        let draw = |cmd: &mut CommandBuffer, i: usize, selected: bool| {
            let x = g.frame_x(keys[i].frame as f64);
            let r = if selected { 5. } else { 3. };
            cmd.push(DrawCommand::Rect {
                rect: Rect::from_min_size(
                    Vec2::new(x - r, row.center().y - r),
                    Vec2::splat(r * 2.),
                ),
                fill: if selected {
                    theme.accent
                } else {
                    theme.warning
                },
                radius: CornerRadius::same(1.),
                stroke: Stroke::new(1., if selected { theme.text } else { theme.border }),
            });
        };
        let mut i = range.start;
        let frames_per_pixel = g.view.visible_frames / g.lane.width().max(1.) as f64;
        while i < range.end {
            if Some(i) != self.selected {
                draw(cmd, i, false);
            }
            let next = keys[i].frame as f64 + frames_per_pixel.max(1.);
            i = (i + 1).max(keys.partition_point(|k| (k.frame as f64) < next));
        }
        if let Some(i) = self.selected.filter(|i| range.contains(i)) {
            draw(cmd, i, true);
        }
        cmd.push(DrawCommand::ClipPop);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::TimelineView;
    fn key(frame: u32) -> AuthorKey {
        AuthorKey {
            frame,
            value: frame as f32,
            ease: Ease::Linear,
        }
    }
    fn geometry() -> TimelineGeometry {
        TimelineGeometry::new(
            Rect::from_min_size(Vec2::ZERO, Vec2::new(600., 100.)),
            TimelineView::new(100.),
        )
    }
    #[test]
    fn drag_clamps_to_neighbors_and_roundtrips() {
        let mut keys = [key(10), key(20), key(30)];
        let original = keys;
        let g = geometry();
        let mut editor = KeyframeEditor::default();
        let pos = Vec2::new(g.frame_x(20.), g.row(0).unwrap().center().y);
        assert!(editor.pointer_down(&keys, g, 0, pos, PointerButton::Primary));
        assert!(editor.pointer_move(&mut keys, Vec2::new(g.frame_x(80.), pos.y), 100));
        assert_eq!(keys[1].frame, 29);
        let edit = editor.pointer_up(&keys, PointerButton::Primary).unwrap();
        assert!(validate_author_keys(&keys, 100));
        assert!(edit.undo(&mut keys));
        assert_eq!(keys, original);
        assert!(edit.redo(&mut keys));
        let delta = editor.nudge(&mut keys, &Key::ArrowLeft, 4, 100).unwrap();
        assert_eq!(keys[1].frame, 25);
        assert!(delta.undo(&mut keys));
        editor.set_value_ease(&mut keys, 99., Ease::Hold).unwrap();
        let mut scratch = Vec::new();
        let track =
            compile_author_keys(&keys, FrameRate::new(10, 1).unwrap(), &mut scratch).unwrap();
        assert_eq!(track.sample(2.95), Some(99.));
    }
    #[test]
    fn million_keys_are_bounded_by_view() {
        let keys: Vec<_> = (0..1_000_000).map(key).collect();
        let g = TimelineGeometry::new(geometry().bounds, TimelineView::new(1_000_000.));
        let mut c = CommandBuffer::new();
        KeyframeEditor::default().render(&mut c, &keys, &g, 0, &ThemePalette::dark());
        assert!(c.len() < 610);
    }
}
