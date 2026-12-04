//! Generic motion and emphasis widgets. Geometry is generated directly into the
//! existing command buffer. Apps supply bounds, colors and timeline progress.
use crate::TextStyle;
use ui_core::{Color, CornerRadius, MotionPose, Rect, Stroke, Vec2};
use ui_render::{CommandBuffer, DrawCommand};
use unicode_segmentation::UnicodeSegmentation;

fn unit(p: f32) -> f32 {
    if p.is_finite() {
        p.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
fn alpha(c: Color, p: f32) -> Color {
    c.with_alpha((c.a as f32 * unit(p)).round() as u8)
}

/// Apply the same motion pose to a panel's drawing and interaction bounds.
/// Returns the transformed bounds for use by the application's layout/hit testing.
pub fn animated_panel(
    cmd: &mut CommandBuffer,
    rect: Rect,
    pose: MotionPose,
    fill: Color,
    border: Color,
    radius: f32,
) -> Rect {
    let r = pose.rect(rect);
    if pose.opacity > 0.0 {
        cmd.push(DrawCommand::Rect {
            rect: r,
            fill: alpha(fill, pose.opacity),
            radius: CornerRadius::same(radius.max(0.0)),
            stroke: Stroke::new(1.0, alpha(border, pose.opacity)),
        });
    }
    r
}

/// Reveal complete extended grapheme clusters, including combining marks,
/// emoji ZWJ sequences, flags and Indic conjuncts. For repeated animation,
/// prepare a GraphemeReveal once instead of rescanning the input.
pub fn revealed_text(text: &str, progress: f32) -> &str {
    let p = unit(progress);
    if p >= 1.0 {
        return text;
    }
    if p == 0.0 {
        return "";
    }
    let count = (text.graphemes(true).count() as f64 * p as f64).floor() as usize;
    let end = text
        .grapheme_indices(true)
        .nth(count)
        .map_or(text.len(), |(i, _)| i);
    &text[..end]
}

/// Borrowed immutable text and a contiguous grapheme-boundary table.
/// Prepare once per changed string; O(1), allocation-free prefix sampling.
#[derive(Debug, Clone)]
pub struct GraphemeReveal<'a> {
    text: &'a str,
    ends: Vec<usize>,
}
impl<'a> GraphemeReveal<'a> {
    pub fn new(text: &'a str) -> Self {
        let ends = text
            .grapheme_indices(true)
            .map(|(i, g)| i + g.len())
            .collect();
        Self { text, ends }
    }
    pub fn len(&self) -> usize {
        self.ends.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
    pub fn prefix(&self, count: usize) -> &'a str {
        if count == 0 {
            ""
        } else {
            &self.text[..self.ends.get(count - 1).copied().unwrap_or(self.text.len())]
        }
    }
    pub fn sample(&self, progress: f32) -> &'a str {
        self.prefix((self.ends.len() as f64 * unit(progress) as f64).floor() as usize)
    }
    pub fn draw(
        &self,
        cmd: &mut CommandBuffer,
        style: TextStyle,
        origin: Vec2,
        color: Color,
        pose: MotionPose,
        progress: f32,
    ) {
        draw_revealed(cmd, self.sample(progress), style, origin, color, pose);
    }
}

pub fn kinetic_text(
    cmd: &mut CommandBuffer,
    text: &str,
    style: TextStyle,
    origin: Vec2,
    color: Color,
    pose: MotionPose,
    reveal: f32,
) {
    draw_revealed(cmd, revealed_text(text, reveal), style, origin, color, pose);
}
fn draw_revealed(
    cmd: &mut CommandBuffer,
    text: &str,
    style: TextStyle,
    origin: Vec2,
    color: Color,
    pose: MotionPose,
) {
    if text.is_empty() || pose.opacity <= 0.0 {
        return;
    }
    let style = style.at((style.size * pose.scale).max(1.0));
    style.draw(cmd, text, origin + pose.offset, alpha(color, pose.opacity));
}

/// Highlight band traverses a clipped region. At both endpoints it is off-screen.
pub fn highlight_sweep(cmd: &mut CommandBuffer, rect: Rect, progress: f32, color: Color) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let w = rect.width() * 0.18;
    let x = rect.min.x - w + (rect.width() + w) * unit(progress);
    cmd.push(DrawCommand::ClipPush { rect });
    cmd.push(DrawCommand::Rect {
        rect: Rect::from_min_size(Vec2::new(x, rect.min.y), Vec2::new(w, rect.height())),
        fill: color,
        radius: CornerRadius::ZERO,
        stroke: Stroke::NONE,
    });
    cmd.push(DrawCommand::ClipPop);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect() -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::new(400.0, 200.0))
    }
    #[test]
    fn utf8_reveal() {
        assert_eq!(revealed_text("A猫B", 0.67), "A猫");
        assert_eq!(revealed_text("A猫B", 1.0), "A猫B");
    }
    #[test]
    fn extended_clusters_and_cached_prefix_agree() {
        let text = "A\u{301}👩‍💻🇨🇦ক্ষ";
        let reveal = GraphemeReveal::new(text);
        assert_eq!(reveal.len(), 4);
        assert_eq!(reveal.prefix(1), "A\u{301}");
        assert_eq!(reveal.prefix(2), "A\u{301}👩‍💻");
        assert_eq!(reveal.prefix(3), "A\u{301}👩‍💻🇨🇦");
        assert_eq!(reveal.prefix(4), text);
        for i in 0..=100 {
            let p = i as f32 / 100.;
            assert_eq!(reveal.sample(p), revealed_text(text, p));
        }
        assert_eq!(reveal.sample(f32::NAN), "");
        assert_eq!(GraphemeReveal::new("").sample(1.), "");
    }
    #[test]
    fn animation_geometry_matches_panel() {
        let mut c = CommandBuffer::default();
        let p = MotionPose {
            offset: Vec2::new(10.0, 0.0),
            scale: 0.5,
            opacity: 0.5,
        };
        let r = animated_panel(&mut c, rect(), p, Color::WHITE, Color::WHITE, 5.0);
        assert_eq!(r, p.rect(rect()));
        assert!(
            matches!(&c.commands()[0],DrawCommand::Rect{rect,fill,..} if *rect==r&&fill.a==128)
        );
    }
}
