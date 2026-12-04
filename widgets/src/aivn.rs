//! Optional manga-inspired presentation components. No application or scene ownership.
use ui_core::{Color, CornerRadius, Rect, Stroke, Vec2};
use ui_render::{CommandBuffer, DrawCommand};

/// Procedural comic-style dot grid. Bounded to 1024 dots per call; no texture needed.
pub fn halftone(cmd: &mut CommandBuffer, rect: Rect, spacing: f32, radius: f32, color: Color) {
    if !spacing.is_finite() || !radius.is_finite() || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let step = spacing
        .max(4.0)
        .max(rect.width() / 32.0)
        .max(rect.height() / 32.0);
    let r = radius.clamp(0.0, step * 0.45);
    if r == 0.0 {
        return;
    }
    let cols = (rect.width() / step).ceil().min(32.0) as usize;
    let rows = (rect.height() / step).ceil().min(32.0) as usize;
    cmd.push(DrawCommand::ClipPush { rect });
    for y in 0..rows {
        for x in 0..cols {
            let center = rect.min + Vec2::new((x as f32 + 0.5) * step, (y as f32 + 0.5) * step);
            cmd.push(DrawCommand::Rect {
                rect: Rect::from_min_size(center - Vec2::splat(r), Vec2::splat(r * 2.0)),
                fill: color,
                radius: CornerRadius::same(r),
                stroke: Stroke::NONE,
            });
        }
    }
    cmd.push(DrawCommand::ClipPop);
}

/// Manga emphasis rays with an open center. Deterministic geometry, at most 96 rays.
pub fn speed_lines(
    cmd: &mut CommandBuffer,
    rect: Rect,
    focus: Vec2,
    count: usize,
    inner: f32,
    color: Color,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 || !inner.is_finite() {
        return;
    }
    let n = count.min(96);
    if n == 0 {
        return;
    }
    let outer = (rect.size().length() + (focus.safe() - rect.min).length()).max(1.0);
    if !outer.is_finite() {
        return;
    }
    let inner = inner.max(0.0).min(outer);
    cmd.push(DrawCommand::ClipPush { rect });
    for i in 0..n {
        let angle = std::f32::consts::TAU * i as f32 / n as f32;
        let dir = Vec2::new(angle.cos(), angle.sin());
        let jitter = (i.wrapping_mul(37) % 17) as f32 / 17.0;
        cmd.push(DrawCommand::Line {
            start: focus.safe() + dir * (inner + (outer - inner) * jitter * 0.35),
            end: focus.safe() + dir * outer,
            stroke: Stroke::new(1.0 + jitter * 1.5, color),
        });
    }
    cmd.push(DrawCommand::ClipPop);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect() -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::new(400.0, 200.0))
    }
    #[test]
    fn effects_are_bounded_and_clipped() {
        let mut c = CommandBuffer::default();
        halftone(&mut c, rect(), 1.0, 1.0, Color::WHITE);
        assert!(c.commands().len() <= 1026);
        let mut d = CommandBuffer::default();
        speed_lines(
            &mut d,
            rect(),
            Vec2::new(200.0, 100.0),
            usize::MAX,
            40.0,
            Color::WHITE,
        );
        assert_eq!(d.commands().len(), 98);
        assert!(matches!(d.commands().last(), Some(DrawCommand::ClipPop)));
    }
}
