//! Generic animated UI controls, built on the existing clock and theme.
//! The consumer owns the actual task progress, focus routing and content.
use crate::{render_progress_bar, ProgressState, TypeRole};
use ui_core::{CornerRadius, Ease, Rect, Stroke, Transition, Vec2};
use ui_platform::{Key, PointerButton};
use ui_render::{CommandBuffer, DrawCommand};
use ui_themes::ThemePalette;

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
/// Display interpolation only. The consumer always reads authoritative progress
/// from its task; no fabricated progress or completion events are emitted.
#[derive(Debug, Clone, Copy)]
pub struct AnimatedProgress {
    motion: Transition,
    actual: f32,
}
impl AnimatedProgress {
    pub fn new(initial: f32) -> Self {
        let actual = unit(initial);
        Self {
            motion: Transition::new(actual),
            actual,
        }
    }
    pub fn actual(&self) -> f32 {
        self.actual
    }
    pub fn update_at(&mut self, actual: f32, now: f64, reduced: bool) -> f32 {
        if actual.is_finite() {
            self.actual = unit(actual);
        }
        self.motion
            .retarget(self.actual, now, 0.18, Ease::OutCubic, reduced);
        self.motion.sample(now, reduced).value.clamp(0.0, 1.0)
    }
    pub fn render(
        &mut self,
        cmd: &mut CommandBuffer,
        bounds: Rect,
        actual: f32,
        theme: &ThemePalette,
    ) {
        if actual.is_finite() {
            self.actual = unit(actual);
        }
        let displayed = self
            .motion
            .live(self.actual, 0.18, Ease::OutCubic)
            .clamp(0.0, 1.0);
        render_progress_bar(cmd, &ProgressState::determinate(displayed), bounds, theme);
    }
}

/// The exact visible region shared by drawing, layout and pointer input.
/// A closing panel may still be drawn while its content is no longer interactive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisclosureLayout {
    pub header: Rect,
    pub full_content: Rect,
    pub visible_content: Option<Rect>,
    pub interactive_content: Option<Rect>,
    pub total_height: f32,
}
#[derive(Debug, Clone, Copy)]
pub struct AnimatedDisclosure {
    expanded: bool,
    motion: Transition,
}
impl AnimatedDisclosure {
    pub fn new(expanded: bool) -> Self {
        Self {
            expanded,
            motion: Transition::new(if expanded { 1.0 } else { 0.0 }),
        }
    }
    pub fn expanded(&self) -> bool {
        self.expanded
    }
    pub fn set_expanded(&mut self, expanded: bool) {
        self.expanded = expanded;
    }
    pub fn pointer_activate(
        &mut self,
        header: Rect,
        pos: Vec2,
        button: PointerButton,
        enabled: bool,
    ) -> bool {
        if enabled && button == PointerButton::Primary && header.contains(pos) {
            self.expanded = !self.expanded;
            true
        } else {
            false
        }
    }
    pub fn key_activate(&mut self, key: &Key, focused: bool, enabled: bool) -> bool {
        if focused && enabled && matches!(key, Key::Enter | Key::Space) {
            self.expanded = !self.expanded;
            true
        } else {
            false
        }
    }
    fn layout(&self, header: Rect, content_height: f32, fraction: f32) -> DisclosureLayout {
        let h = if content_height.is_finite() {
            content_height.max(0.0)
        } else {
            0.0
        };
        let full = Rect::from_min_size(
            Vec2::new(header.min.x, header.max.y),
            Vec2::new(header.width().max(0.0), h),
        );
        let visible = h * unit(fraction);
        let region = (visible > 0.0 && full.width() > 0.0)
            .then(|| Rect::from_min_size(full.min, Vec2::new(full.width(), visible)));
        DisclosureLayout {
            header,
            full_content: full,
            visible_content: region,
            interactive_content: if self.expanded { region } else { None },
            total_height: header.height().max(0.0) + visible,
        }
    }
    pub fn layout_at(
        &mut self,
        header: Rect,
        content_height: f32,
        now: f64,
        reduced: bool,
    ) -> DisclosureLayout {
        self.motion.retarget(
            if self.expanded { 1.0 } else { 0.0 },
            now,
            0.22,
            Ease::InOut,
            reduced,
        );
        self.layout(
            header,
            content_height,
            self.motion.sample(now, reduced).value,
        )
    }
    /// Native disclosure with clipped content and visible focus indication.
    /// Route content events through returned interactive_content and the app's
    /// focus manager. Header activation uses explicit pointer/key event methods.
    pub fn render<F>(
        &mut self,
        cmd: &mut CommandBuffer,
        header: Rect,
        content_height: f32,
        label: &str,
        hovered: bool,
        focused: bool,
        enabled: bool,
        theme: &ThemePalette,
        body: F,
    ) -> DisclosureLayout
    where
        F: FnOnce(&mut CommandBuffer, Rect, Option<Rect>),
    {
        let fraction = self
            .motion
            .live(if self.expanded { 1.0 } else { 0.0 }, 0.22, Ease::InOut);
        let layout = self.layout(header, content_height, fraction);
        cmd.push(DrawCommand::Rect {
            rect: header,
            fill: if hovered && enabled {
                theme.elevated_high
            } else {
                theme.elevated
            },
            radius: CornerRadius::same(6.),
            stroke: Stroke::new(
                if focused && enabled { 2. } else { 1. },
                if focused && enabled {
                    theme.accent
                } else {
                    theme.border
                },
            ),
        });
        let center = Vec2::new(header.min.x + 14., header.center().y);
        let angle = unit(fraction) * std::f32::consts::FRAC_PI_2;
        let map = |p: Vec2| {
            center
                + Vec2::new(
                    p.x * angle.cos() - p.y * angle.sin(),
                    p.x * angle.sin() + p.y * angle.cos(),
                )
        };
        let fg = if enabled {
            theme.text
        } else {
            theme.text_muted
        };
        let stroke = Stroke::new(1.6, fg);
        cmd.push(DrawCommand::ClipPush { rect: header });
        cmd.push(DrawCommand::Line {
            start: map(Vec2::new(-2.5, -4.)),
            end: map(Vec2::new(2.5, 0.)),
            stroke,
        });
        cmd.push(DrawCommand::Line {
            start: map(Vec2::new(2.5, 0.)),
            end: map(Vec2::new(-2.5, 4.)),
            stroke,
        });
        let style = TypeRole::Label.style();
        let shown = ui_render::fit_text(label, style.size, false, (header.width() - 32.).max(0.));
        style.draw(
            cmd,
            &shown,
            Vec2::new(
                header.min.x + 26.,
                header.min.y + style.centre_offset(header.height()),
            ),
            fg,
        );
        cmd.push(DrawCommand::ClipPop);
        if let Some(clip) = layout.visible_content {
            cmd.push(DrawCommand::ClipPush { rect: clip });
            body(
                cmd,
                layout.full_content,
                if enabled {
                    layout.interactive_content
                } else {
                    None
                },
            );
            cmd.push(DrawCommand::ClipPop);
        }
        DisclosureLayout {
            interactive_content: if enabled {
                layout.interactive_content
            } else {
                None
            },
            ..layout
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_core::Color;
    fn header() -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::new(160., 28.))
    }
    #[test]
    fn disclosure_activation_clip_and_reverse() {
        let mut d = AnimatedDisclosure::new(false);
        assert!(!d.pointer_activate(header(), Vec2::new(5., 5.), PointerButton::Primary, false));
        assert!(d.pointer_activate(header(), Vec2::new(5., 5.), PointerButton::Primary, true));
        d.layout_at(header(), 100., 0., false);
        let mid = d.layout_at(header(), 100., 0.11, false);
        assert!((mid.total_height - 78.).abs() < 0.001);
        assert_eq!(mid.visible_content, mid.interactive_content);
        assert!(d.key_activate(&Key::Space, true, true));
        let reversed = d.layout_at(header(), 100., 0.11, false);
        assert_eq!(reversed.visible_content, mid.visible_content);
        assert!(reversed.interactive_content.is_none());
        assert!(d
            .layout_at(header(), 100., 1., false)
            .visible_content
            .is_none());
        assert!(d.key_activate(&Key::Enter, true, true));
        assert_eq!(d.layout_at(header(), 100., 1., true).total_height, 128.);
    }
    #[test]
    fn progress_is_display_only() {
        let mut p = AnimatedProgress::new(0.0);
        assert_eq!(p.update_at(0.7, 0., false), 0.);
        assert_eq!(p.actual(), 0.7);
        let v = p.update_at(0.7, 0.09, false);
        assert!(v > 0. && v < 0.7);
        assert_eq!(p.update_at(f32::NAN, 1., false), 0.7);
        assert_eq!(p.update_at(0.2, 1., true), 0.2);
    }
    #[test]
    fn reduced_motion_native_clips_content() {
        ui_core::motion::set_instant(true);
        let mut d = AnimatedDisclosure::new(true);
        let mut cmd = CommandBuffer::new();
        let mut called = false;
        let l = d.render(
            &mut cmd,
            header(),
            60.,
            "Details",
            false,
            true,
            true,
            &ThemePalette::dark(),
            |c, r, interactive| {
                called = true;
                assert_eq!(Some(r), interactive);
                c.push(DrawCommand::Rect {
                    rect: r,
                    fill: Color::WHITE,
                    radius: CornerRadius::ZERO,
                    stroke: Stroke::NONE,
                });
            },
        );
        assert!(called);
        assert_eq!(l.total_height, 88.);
        assert!(matches!(cmd.commands().last(), Some(DrawCommand::ClipPop)));
    }
}
