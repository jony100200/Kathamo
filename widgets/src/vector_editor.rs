//! App-owned vector path editing. The widget owns only selection and gesture
//! state; one completed gesture returns one reversible element delta.
use ui_core::{Color, CornerRadius, Rect, Stroke, Vec2};
use ui_platform::{Key, PointerButton};
use ui_render::{
    CommandBuffer, DrawCommand, VectorElement as El, VectorPoint as Pt, VectorTransform as Tf,
};
use ui_themes::ThemePalette;

const MAX_EDIT_ELEMENTS: usize = 16_384;
const MAX_COORD: f64 = 1.0e7;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleKind {
    Anchor,
    Control1,
    Control2,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathHandle {
    pub element: usize,
    pub kind: HandleKind,
}
impl PathHandle {
    pub fn point(self, source: &[El]) -> Option<Pt> {
        let e = *source.get(self.element)?;
        match (self.kind, e) {
            (
                HandleKind::Anchor,
                El::MoveTo(p) | El::LineTo(p) | El::QuadTo(_, p) | El::CurveTo(_, _, p),
            ) => Some(p),
            (HandleKind::Control1, El::QuadTo(p, _) | El::CurveTo(p, _, _)) => Some(p),
            (HandleKind::Control2, El::CurveTo(_, p, _)) => Some(p),
            _ => None,
        }
    }
    fn replace(self, e: El, p: Pt) -> Option<El> {
        if !valid(p) {
            return None;
        }
        match (self.kind, e) {
            (HandleKind::Anchor, El::MoveTo(_)) => Some(El::MoveTo(p)),
            (HandleKind::Anchor, El::LineTo(_)) => Some(El::LineTo(p)),
            (HandleKind::Anchor, El::QuadTo(a, _)) => Some(El::QuadTo(a, p)),
            (HandleKind::Anchor, El::CurveTo(a, b, _)) => Some(El::CurveTo(a, b, p)),
            (HandleKind::Control1, El::QuadTo(_, b)) => Some(El::QuadTo(p, b)),
            (HandleKind::Control1, El::CurveTo(_, b, c)) => Some(El::CurveTo(p, b, c)),
            (HandleKind::Control2, El::CurveTo(a, _, c)) => Some(El::CurveTo(a, p, c)),
            _ => None,
        }
    }
}
fn valid(p: Pt) -> bool {
    p.x.abs() <= MAX_COORD && p.y.abs() <= MAX_COORD
}
fn inverse(t: Tf) -> Option<Tf> {
    if !t
        .as_coeffs()
        .iter()
        .all(|v| v.is_finite() && v.abs() <= MAX_COORD)
        || t.determinant().abs() <= 1e-12
    {
        return None;
    }
    Some(t.inverse())
}
fn screen(t: Tf, p: Pt) -> Option<Vec2> {
    let p = t * p;
    valid(p).then(|| Vec2::new(p.x as f32, p.y as f32))
}
fn local(t: Tf, p: Vec2) -> Option<Pt> {
    let p = t * Pt::new(p.x as f64, p.y as f64);
    valid(p).then_some(p)
}
fn handles(source: &[El]) -> impl Iterator<Item = PathHandle> + '_ {
    source.iter().enumerate().flat_map(|(i, e)| {
        let kinds = match e {
            El::MoveTo(_) | El::LineTo(_) => [Some(HandleKind::Anchor), None, None],
            El::QuadTo(_, _) => [Some(HandleKind::Anchor), Some(HandleKind::Control1), None],
            El::CurveTo(_, _, _) => [
                Some(HandleKind::Anchor),
                Some(HandleKind::Control1),
                Some(HandleKind::Control2),
            ],
            El::ClosePath => [None, None, None],
        };
        kinds
            .into_iter()
            .flatten()
            .map(move |kind| PathHandle { element: i, kind })
    })
}
/// Small checked delta; applications may incorporate it into document history.
/// No complete path snapshot is required. Structural edits invalidate indices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPointEdit {
    pub handle: PathHandle,
    pub before: El,
    pub after: El,
}
impl PathPointEdit {
    pub fn undo(self, source: &mut [El]) -> bool {
        self.swap(source, self.after, self.before)
    }
    pub fn redo(self, source: &mut [El]) -> bool {
        self.swap(source, self.before, self.after)
    }
    fn swap(self, source: &mut [El], expect: El, value: El) -> bool {
        let Some(e) = source.get_mut(self.handle.element) else {
            return false;
        };
        if *e != expect {
            return false;
        }
        *e = value;
        true
    }
}
#[derive(Debug, Clone, Copy)]
struct Drag {
    edit: PathPointEdit,
    inverse: Tf,
    origin: Pt,
    grab: Pt,
}
#[derive(Debug, Default)]
pub struct VectorPathEditor {
    selected: Option<PathHandle>,
    drag: Option<Drag>,
}
impl VectorPathEditor {
    pub fn selected(&self) -> Option<PathHandle> {
        self.selected
    }
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// Call before replacing/reordering path elements, changing documents or
    /// transforms during a gesture. If a drag exists, cancel against the old source first.
    pub fn clear_selection(&mut self) -> bool {
        if self.drag.is_some() {
            return false;
        }
        self.selected = None;
        true
    }
    pub fn hit_handle(
        &self,
        source: &[El],
        view: Tf,
        clip: Rect,
        pos: Vec2,
        radius: f32,
    ) -> Option<PathHandle> {
        if source.len() > MAX_EDIT_ELEMENTS
            || !clip.contains(pos)
            || !radius.is_finite()
            || radius <= 0.0
            || inverse(view).is_none()
        {
            return None;
        }
        let mut best = None;
        let mut distance = radius.min(32.).powi(2);
        for h in handles(source) {
            let Some(p) = h.point(source).and_then(|p| screen(view, p)) else {
                continue;
            };
            if !clip.contains(p) {
                continue;
            }
            let d = (p - pos).length_sq();
            if d <= distance {
                // Prefer the already selected handle on coincident points.
                if d == distance && best.is_some() && Some(h) != self.selected {
                    continue;
                }
                distance = d;
                best = Some(h);
            }
        }
        best
    }
    /// Select and capture the primary pointer. The consumer routes subsequent
    /// move/release events to this widget even outside the canvas clip.
    pub fn pointer_down(
        &mut self,
        source: &[El],
        view: Tf,
        clip: Rect,
        pos: Vec2,
        button: PointerButton,
    ) -> bool {
        if self.drag.is_some() || button != PointerButton::Primary || !clip.contains(pos) {
            return false;
        }
        let Some(h) = self.hit_handle(source, view, clip, pos, 8.) else {
            self.selected = None;
            return false;
        };
        let Some(inv) = inverse(view) else {
            return false;
        };
        let Some(grab) = local(inv, pos) else {
            return false;
        };
        let Some(origin) = h.point(source) else {
            return false;
        };
        let before = source[h.element];
        self.selected = Some(h);
        self.drag = Some(Drag {
            edit: PathPointEdit {
                handle: h,
                before,
                after: before,
            },
            inverse: inv,
            origin,
            grab,
        });
        true
    }
    /// Preview an edit in place. No geometry cloning, tessellation or history
    /// allocation here. The app refreshes its prepared vector only on changes.
    pub fn pointer_move(&mut self, source: &mut [El], pos: Vec2) -> bool {
        let Some(d) = self.drag.as_mut() else {
            return false;
        };
        let Some(p) = local(d.inverse, pos) else {
            return false;
        };
        let Some(value) = d
            .edit
            .handle
            .replace(d.edit.before, d.origin + (p - d.grab))
        else {
            return false;
        };
        let Some(e) = source.get_mut(d.edit.handle.element) else {
            self.drag = None;
            return false;
        };
        if *e != d.edit.after {
            self.drag = None;
            return false;
        }
        if *e == value {
            return false;
        }
        *e = value;
        d.edit.after = value;
        true
    }
    /// Finish the gesture and return exactly one edit, if anything changed.
    pub fn pointer_up(&mut self, source: &[El], button: PointerButton) -> Option<PathPointEdit> {
        if button != PointerButton::Primary {
            return None;
        }
        let d = self.drag.take()?;
        (d.edit.before != d.edit.after && source.get(d.edit.handle.element) == Some(&d.edit.after))
            .then_some(d.edit)
    }
    pub fn cancel(&mut self, source: &mut [El]) -> bool {
        let Some(d) = self.drag.take() else {
            return false;
        };
        d.edit.undo(source)
    }
    /// Focus routing is owned by the consumer. Tab navigation can use this
    /// method with shift to select the previous handle without a temporary list.
    pub fn select_next(&mut self, source: &[El], backwards: bool) -> Option<PathHandle> {
        if self.drag.is_some() || source.len() > MAX_EDIT_ELEMENTS {
            return self.selected;
        }
        let mut first = None;
        let mut last = None;
        let mut previous = None;
        let mut next = None;
        let mut seen = false;
        for h in handles(source) {
            first.get_or_insert(h);
            if seen && next.is_none() {
                next = Some(h);
            }
            if Some(h) == self.selected {
                seen = true;
                previous = last;
            }
            last = Some(h);
        }
        self.selected = if backwards {
            previous.or(last)
        } else {
            next.or(first)
        };
        self.selected
    }
    /// Move a selected handle by a logical-screen distance using arrow keys.
    /// Shift is supplied by the app as a larger step. Returns a checked delta.
    pub fn nudge(
        &mut self,
        source: &mut [El],
        view: Tf,
        key: &Key,
        step: f32,
    ) -> Option<PathPointEdit> {
        if self.drag.is_some() || !step.is_finite() || step <= 0.0 {
            return None;
        }
        let h = self.selected?;
        let p = h.point(source)?;
        let delta = match key {
            Key::ArrowLeft => Vec2::new(-step, 0.),
            Key::ArrowRight => Vec2::new(step, 0.),
            Key::ArrowUp => Vec2::new(0., -step),
            Key::ArrowDown => Vec2::new(0., step),
            _ => return None,
        };
        let t = inverse(view)?;
        let [a, b, c, d, _, _] = t.as_coeffs();
        let local_delta = ui_render::VectorPoint::new(
            a * delta.x as f64 + c * delta.y as f64,
            b * delta.x as f64 + d * delta.y as f64,
        );
        let before = source[h.element];
        let after = h.replace(before, Pt::new(p.x + local_delta.x, p.y + local_delta.y))?;
        if before == after {
            return None;
        }
        let edit = PathPointEdit {
            handle: h,
            before,
            after,
        };
        edit.redo(source).then_some(edit)
    }
    /// Draw editable outlines, control guides and handles on top of the app's
    /// own artwork. All geometry is clipped to the supplied viewport.
    pub fn render(
        &self,
        cmd: &mut CommandBuffer,
        source: &[El],
        view: Tf,
        clip: Rect,
        theme: &ThemePalette,
    ) {
        if source.len() > MAX_EDIT_ELEMENTS
            || inverse(view).is_none()
            || clip.width() <= 0.
            || clip.height() <= 0.
        {
            return;
        }
        cmd.push(DrawCommand::ClipPush { rect: clip });
        let mut last = None;
        let mut start = None;
        let line = |cmd: &mut CommandBuffer, a: Vec2, b: Vec2, color: Color, width: f32| {
            cmd.push(DrawCommand::Line {
                start: a,
                end: b,
                stroke: Stroke::new(width, color),
            })
        };
        let curve = |cmd: &mut CommandBuffer, a: Vec2, b: Vec2, c: Vec2, d: Vec2| {
            cmd.push(DrawCommand::CubicBezier {
                start: a,
                ctrl1: b,
                ctrl2: c,
                end: d,
                stroke: Stroke::new(1.5, theme.accent),
            })
        };
        for e in source {
            match *e {
                El::MoveTo(p) => {
                    last = screen(view, p);
                    start = last;
                }
                El::LineTo(p) => {
                    let next = screen(view, p);
                    if let (Some(a), Some(b)) = (last, next) {
                        line(cmd, a, b, theme.accent, 1.5);
                    }
                    last = next;
                }
                El::QuadTo(p, q) => {
                    let next = screen(view, q);
                    if let (Some(a), Some(b), Some(d)) = (last, screen(view, p), next) {
                        curve(cmd, a, a + (b - a) * (2. / 3.), d + (b - d) * (2. / 3.), d);
                        line(cmd, a, b, theme.text_muted, 1.);
                        line(cmd, b, d, theme.text_muted, 1.);
                    }
                    last = next;
                }
                El::CurveTo(p, q, r) => {
                    let next = screen(view, r);
                    if let (Some(a), Some(b), Some(c), Some(d)) =
                        (last, screen(view, p), screen(view, q), next)
                    {
                        curve(cmd, a, b, c, d);
                        line(cmd, a, b, theme.text_muted, 1.);
                        line(cmd, c, d, theme.text_muted, 1.);
                    }
                    last = next;
                }
                El::ClosePath => {
                    if let (Some(a), Some(b)) = (last, start) {
                        line(cmd, a, b, theme.accent, 1.5);
                    }
                    last = start;
                }
            }
        }
        for h in handles(source) {
            let Some(p) = h.point(source).and_then(|p| screen(view, p)) else {
                continue;
            };
            if !clip.contains(p) {
                continue;
            }
            let selected = Some(h) == self.selected;
            let size = if selected { 10. } else { 8. };
            cmd.push(DrawCommand::Rect {
                rect: Rect::from_min_size(p - Vec2::splat(size * 0.5), Vec2::splat(size)),
                fill: if selected { theme.accent } else { theme.canvas },
                radius: CornerRadius::same(if h.kind == HandleKind::Anchor {
                    1.
                } else {
                    size * 0.5
                }),
                stroke: Stroke::new(1.5, if selected { theme.text } else { theme.accent }),
            });
        }
        cmd.push(DrawCommand::ClipPop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> Vec<El> {
        vec![
            El::MoveTo(Pt::new(10., 10.)),
            El::CurveTo(Pt::new(20., 5.), Pt::new(40., 5.), Pt::new(50., 10.)),
        ]
    }
    fn clip() -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::splat(200.))
    }
    #[test]
    fn drag_rotated_and_scaled_handle_with_checked_history() {
        let mut path = source();
        let original = path.clone();
        let view =
            Tf::translate((80., 20.)) * Tf::rotate(std::f64::consts::FRAC_PI_2) * Tf::scale(2.);
        let mut ed = VectorPathEditor::default();
        let pos = screen(view, Pt::new(20., 5.)).unwrap();
        assert!(ed.pointer_down(
            &path,
            view,
            clip(),
            pos + Vec2::new(1., 0.),
            PointerButton::Primary
        ));
        assert_eq!(ed.selected().unwrap().kind, HandleKind::Control1);
        assert!(ed.pointer_move(&mut path, pos + Vec2::new(1., 20.)));
        let p = ed.selected().unwrap().point(&path).unwrap();
        assert!((p.x - 30.).abs() < 1e-6 && (p.y - 5.).abs() < 1e-6);
        let edit = ed.pointer_up(&path, PointerButton::Primary).unwrap();
        assert!(edit.undo(&mut path));
        assert_eq!(path, original);
        assert!(edit.redo(&mut path));
        assert!(!edit.redo(&mut path));
        assert!(ui_render::VectorPath::new(&path, ui_render::FillRule::NonZero).is_ok());
    }
    #[test]
    fn cancel_keyboard_and_clip() {
        let mut path = source();
        let original = path.clone();
        let mut ed = VectorPathEditor::default();
        assert!(!ed.pointer_down(
            &path,
            Tf::scale(0.),
            clip(),
            Vec2::new(10., 10.),
            PointerButton::Primary
        ));
        assert!(ed.pointer_down(
            &path,
            Tf::IDENTITY,
            clip(),
            Vec2::new(10., 10.),
            PointerButton::Primary
        ));
        assert!(ed.pointer_move(&mut path, Vec2::new(15., 20.)));
        assert!(ed.cancel(&mut path));
        assert_eq!(path, original);
        assert_eq!(ed.select_next(&path, false).unwrap().element, 1);
        let edit = ed
            .nudge(&mut path, Tf::scale(2.), &Key::ArrowRight, 4.)
            .unwrap();
        assert_eq!(edit.handle.point(&path), Some(Pt::new(52., 10.)));
        assert!(edit.undo(&mut path));
        let mut cmd = CommandBuffer::new();
        ed.render(&mut cmd, &path, Tf::IDENTITY, clip(), &ThemePalette::dark());
        assert!(matches!(
            cmd.commands().first(),
            Some(DrawCommand::ClipPush { .. })
        ));
        assert!(matches!(cmd.commands().last(), Some(DrawCommand::ClipPop)));
    }
    #[test]
    fn external_edit_is_not_overwritten() {
        let mut path = source();
        let mut ed = VectorPathEditor::default();
        ed.pointer_down(
            &path,
            Tf::IDENTITY,
            clip(),
            Vec2::new(10., 10.),
            PointerButton::Primary,
        );
        path[0] = El::MoveTo(Pt::new(33., 33.));
        assert!(!ed.pointer_move(&mut path, Vec2::new(20., 20.)));
        assert_eq!(path[0], El::MoveTo(Pt::new(33., 33.)));
        assert!(!ed.is_dragging());
    }
}
