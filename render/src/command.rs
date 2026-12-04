//! Drawing commands, vertex structures, and render batching primitives.

use ui_core::{Color, CornerRadius, Rect, Stroke, Vec2};

#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    Rect {
        rect: Rect,
        fill: Color,
        radius: CornerRadius,
        stroke: Stroke,
    },
    /// Gradient surface with a subtle top-edge lighting treatment, rendered in one SDF quad.
    Surface {
        rect: Rect,
        fill_top: Color,
        fill_bottom: Color,
        radius: CornerRadius,
        stroke: Stroke,
        rim_strength: f32,
    },
    /// Analytical feathered shadow. No intermediate shadow bitmap is required.
    SoftShadow {
        rect: Rect,
        radius: CornerRadius,
        color: Color,
        offset: Vec2,
        blur: f32,
        spread: f32,
    },
    Line {
        start: Vec2,
        end: Vec2,
        stroke: Stroke,
    },
    CubicBezier {
        start: Vec2,
        ctrl1: Vec2,
        ctrl2: Vec2,
        end: Vec2,
        stroke: Stroke,
    },
    Text {
        text: String,
        pos: Vec2,
        size: f32,
        color: Color,
        strong: bool,
    },
    /// Frosted glass: blurs what is already drawn beneath `rect`, then tints it.
    /// Backends without frame copies draw the tint as a near-opaque panel.
    Backdrop {
        rect: Rect,
        radius: CornerRadius,
        tint: Color,
    },
    /// Monospace text for code, logs and aligned numbers.
    /// Text in a chosen face with letter spacing (`tracking`, extra logical pixels after
    /// each glyph). `Text` stays the simple regular/strong form.
    StyledText {
        text: String,
        pos: Vec2,
        size: f32,
        color: Color,
        face: crate::text::Face,
        tracking: f32,
    },
    Code {
        text: String,
        pos: Vec2,
        size: f32,
        color: Color,
    },
    ClipPush {
        rect: Rect,
    },
    ClipPop,
    /// Monochrome SVG icon (e.g. Tabler) rasterized by the backend and tinted with `color`.
    Icon {
        id: &'static str,
        svg: &'static str,
        rect: Rect,
        color: Color,
    },
    /// Textured quad / image blit (for 2D raster layers, video frames, or 3D viewport FBOs).
    Image {
        rect: Rect,
        texture_id: u64,
        uv_rect: Rect,
        tint: Color,
    },
    /// Draw cached image/vector pixels at an affine pose without re-rasterization.
    AffineImage {
        quad: crate::AffineImage,
        texture_id: u64,
        uv_rect: Rect,
        tint: Color,
    },
    /// Retained triangle mesh, direct GPU rasterization (single-sample solid paint).
    #[cfg(feature = "vector-mesh")]
    VectorMesh {
        mesh: crate::VectorMesh,
        transform: crate::VectorTransform,
        color: Color,
    },
    /// Direct two-to-four-stop linear or radial mesh paint.
    #[cfg(feature = "vector-mesh")]
    GradientMesh {
        mesh: crate::VectorMesh,
        transform: crate::VectorTransform,
        gradient: crate::MeshGradient,
    },
}

/// Byte offsets are bounded by the frame arena's one-MiB limit.
/// Retain a native-width command index so insertion cannot truncate it.
#[derive(Debug, Clone, Copy)]
struct TextSpan {
    command: usize,
    start: u32,
    end: u32,
}

/// Per-frame text storage counters. Counts growth requests on the borrowed
/// submission path, not system allocator calls or externally built strings.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTextStats {
    pub reused: usize,
    pub grew: usize,
    pub retained_bytes: usize,
    pub command_capacity_bytes: usize,
    pub arena_capacity_bytes: usize,
    pub arena_texts: usize,
}

#[derive(Debug, Default)]
pub struct CommandBuffer {
    commands: Vec<DrawCommand>,
    text_scratch: Vec<String>,
    borrowed_text_indices: Vec<usize>,
    text_scratch_bytes: usize,
    text_reused: usize,
    text_grew: usize,
    disable_text_recycling: bool,
    arena_enabled: bool,
    arena: String,
    arena_ranges: Vec<TextSpan>,
    materialized: std::sync::OnceLock<Vec<DrawCommand>>,
}

// Scratch is derived frame state. Cloning a String does not preserve its spare
// capacity, so copying the byte counter would corrupt pool accounting.
impl Clone for CommandBuffer {
    fn clone(&self) -> Self {
        Self {
            commands: self.commands.clone(),
            disable_text_recycling: self.disable_text_recycling,
            arena_enabled: self.arena_enabled,
            arena: self.arena.clone(),
            arena_ranges: self.arena_ranges.clone(),
            ..Self::default()
        }
    }
}

impl CommandBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        // Recycle frame-owned text storage. Keep the pool bounded even after a huge frame.
        self.materialized.take();
        self.arena.clear();
        self.arena_ranges.clear();
        if self.arena.capacity() > 1024 * 1024 || !self.arena_enabled {
            self.arena = String::new();
        }
        if self.arena_ranges.capacity() > 16384 || !self.arena_enabled {
            self.arena_ranges = Vec::new();
        }
        self.text_reused = 0;
        self.text_grew = 0;
        if self.disable_text_recycling {
            self.commands.clear();
            return;
        }
        let start = self.text_scratch.len();
        for index in self.borrowed_text_indices.drain(..) {
            let Some(DrawCommand::Text { text, .. } | DrawCommand::StyledText { text, .. }) =
                self.commands.get_mut(index)
            else {
                continue;
            };
            let mut text = std::mem::take(text);
            let capacity = text.capacity();
            if capacity > 0
                && self.text_scratch.len() < 4096
                && capacity <= 1024 * 1024 - self.text_scratch_bytes
            {
                text.clear();
                self.text_scratch_bytes += capacity;
                self.text_scratch.push(text);
            }
        }
        self.commands.clear();
        self.text_scratch[start..].reverse();
    }

    fn borrow_text(&mut self, text: &str) -> String {
        if self.arena_enabled && self.arena_ranges.len() < 16384 {
            let start = self.arena.len();
            if let Some(end) = start
                .checked_add(text.len())
                .filter(|&end| end <= 1024 * 1024)
            {
                if !text.is_empty() {
                    if end <= self.arena.capacity() {
                        self.text_reused += 1;
                    } else {
                        self.text_grew += 1;
                    }
                }
                self.arena.push_str(text);
                self.arena_ranges.push(TextSpan {
                    command: self.commands.len(),
                    start: start as u32,
                    end: end as u32,
                });
                return String::new();
            }
        }
        let mut owned = self.text_scratch.pop().unwrap_or_default();
        self.text_scratch_bytes -= owned.capacity();
        if !text.is_empty() {
            if owned.capacity() >= text.len() {
                self.text_reused += 1;
            } else {
                self.text_grew += 1;
            }
        }
        owned.push_str(text);
        if !self.disable_text_recycling && self.borrowed_text_indices.len() < 4096 {
            self.borrowed_text_indices.push(self.commands.len());
        }
        owned
    }

    /// Borrowed text submission reuses a previous frame's allocation.
    pub fn push_text(&mut self, text: &str, pos: Vec2, size: f32, color: Color, strong: bool) {
        let text = self.borrow_text(text);
        self.push(DrawCommand::Text {
            text,
            pos,
            size,
            color,
            strong,
        });
    }

    /// Styled text shares the same bounded string pool and optional frame arena.
    pub fn push_styled_text(
        &mut self,
        text: &str,
        pos: Vec2,
        size: f32,
        color: Color,
        face: crate::text::Face,
        tracking: f32,
    ) {
        let text = self.borrow_text(text);
        self.push(DrawCommand::StyledText {
            text,
            pos,
            size,
            color,
            face,
            tracking,
        });
    }

    /// Inspect retained payload capacity (not allocator overhead).
    pub fn scratch_text_capacity(&self) -> usize {
        self.text_scratch_bytes
    }

    pub fn frame_text_stats(&self) -> FrameTextStats {
        FrameTextStats {
            reused: self.text_reused,
            grew: self.text_grew,
            retained_bytes: self.text_scratch_bytes,
            command_capacity_bytes: self.commands.capacity() * std::mem::size_of::<DrawCommand>(),
            arena_capacity_bytes: self.arena.capacity(),
            arena_texts: self.arena_ranges.len(),
        }
    }

    /// Disable retention for constrained workloads or controlled comparisons.
    pub fn set_text_recycling(&mut self, enabled: bool) {
        self.disable_text_recycling = !enabled;
        if !enabled {
            self.text_scratch = Vec::new();
            self.borrowed_text_indices = Vec::new();
            self.text_scratch_bytes = 0;
        }
    }

    /// Opt into contiguous UTF-8 storage for borrowed text submissions.
    /// Existing commands remain readable when the mode changes mid-frame.
    /// Legacy commands() inspection expands an owned snapshot only on demand.
    pub fn set_text_arena(&mut self, enabled: bool) {
        self.arena_enabled = enabled;
    }

    pub fn trim_scratch(&mut self) {
        self.text_scratch = Vec::new();
        self.text_scratch_bytes = 0;
        self.commands.shrink_to_fit();
        self.borrowed_text_indices.shrink_to_fit();
        self.arena.shrink_to_fit();
        self.arena_ranges.shrink_to_fit();
        self.materialized.take();
    }

    pub fn push(&mut self, cmd: DrawCommand) {
        self.materialized.take();
        self.commands.push(cmd);
    }

    pub fn insert(&mut self, index: usize, cmd: DrawCommand) {
        self.materialized.take();
        if index <= self.commands.len() {
            for span in &mut self.arena_ranges {
                if span.command >= index {
                    span.command += 1;
                }
            }
            for tracked in &mut self.borrowed_text_indices {
                if *tracked >= index {
                    *tracked += 1;
                }
            }
            self.commands.insert(index, cmd);
        } else {
            self.commands.push(cmd);
        }
    }

    /// Compatibility view. Native renderers consume the borrowed stream instead.
    pub fn commands(&self) -> &[DrawCommand] {
        if self.arena_ranges.is_empty() {
            return &self.commands;
        }
        self.materialized.get_or_init(|| {
            self.render_commands()
                .map(|(cmd, arena_text)| {
                    let mut owned = cmd.clone();
                    if let (
                        DrawCommand::Text { text, .. } | DrawCommand::StyledText { text, .. },
                        Some(value),
                    ) = (&mut owned, arena_text)
                    {
                        text.push_str(value);
                    }
                    owned
                })
                .collect()
        })
    }

    /// Frame-order stream, with the UTF-8 payload borrowed directly from the arena.
    pub(crate) fn render_commands(&self) -> impl Iterator<Item = (&DrawCommand, Option<&str>)> {
        let mut ranges = self.arena_ranges.iter().peekable();
        self.commands.iter().enumerate().map(move |(i, cmd)| {
            let text = if ranges.peek().is_some_and(|span| span.command == i) {
                ranges
                    .next()
                    .map(|span| &self.arena[span.start as usize..span.end as usize])
            } else {
                None
            };
            (cmd, text)
        })
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Emits high-contrast text with an infallible subpixel outline stroke (ideal for subtitles and manga captions).
    pub fn push_text_with_outline(
        &mut self,
        text: impl Into<String>,
        pos: Vec2,
        size: f32,
        color: Color,
        outline_color: Color,
        outline_width: f32,
        strong: bool,
    ) {
        let text_str = text.into();
        let w = outline_width.max(0.5);
        let offsets = [
            Vec2::new(-w, 0.0),
            Vec2::new(w, 0.0),
            Vec2::new(0.0, -w),
            Vec2::new(0.0, w),
            Vec2::new(-w * 0.707, -w * 0.707),
            Vec2::new(w * 0.707, -w * 0.707),
            Vec2::new(-w * 0.707, w * 0.707),
            Vec2::new(w * 0.707, w * 0.707),
        ];
        for off in offsets {
            self.push_text(&text_str, pos + off, size, outline_color, strong);
        }
        self.push(DrawCommand::Text {
            text: text_str,
            pos,
            size,
            color,
            strong,
        });
    }

    /// Emits text with a cinematic soft drop shadow.
    pub fn push_text_with_shadow(
        &mut self,
        text: impl Into<String>,
        pos: Vec2,
        size: f32,
        color: Color,
        shadow_color: Color,
        shadow_offset: Vec2,
        strong: bool,
    ) {
        let text_str = text.into();
        self.push_text(&text_str, pos + shadow_offset, size, shadow_color, strong);
        self.push(DrawCommand::Text {
            text: text_str,
            pos,
            size,
            color,
            strong,
        });
    }
}

#[cfg(test)]
mod scratch_tests {
    use super::*;
    #[test]
    fn compact_frame_span_storage() {
        let old = std::mem::size_of::<(usize, std::ops::Range<usize>)>();
        let new = std::mem::size_of::<TextSpan>();
        assert!(new <= old);
        eprintln!("frame span: {old} -> {new} bytes");
    }
    #[test]
    fn styled_text_shares_storage_and_preserves_metadata() {
        let mut buf = CommandBuffer::new();
        for arena in [false, true] {
            buf.clear();
            buf.set_text_arena(arena);
            for _ in 0..2 {
                buf.push_styled_text(
                    "বাংলা",
                    Vec2::ZERO,
                    14.,
                    Color::WHITE,
                    crate::text::Face::Regular,
                    0.5,
                );
                assert!(
                    matches!(&buf.commands()[0],DrawCommand::StyledText{text,tracking,..} if text=="বাংলা"&&*tracking==0.5)
                );
                if arena {
                    assert_eq!(buf.frame_text_stats().arena_texts, 1);
                }
                buf.clear();
            }
            buf.push_styled_text(
                "বাংলা",
                Vec2::ZERO,
                14.,
                Color::WHITE,
                crate::text::Face::Regular,
                0.5,
            );
            assert_eq!(buf.frame_text_stats().grew, 0);
            assert_eq!(buf.frame_text_stats().reused, 1);
        }
    }
    #[test]
    fn arena_preserves_unicode_order_insert_clone_and_mode_changes() {
        let mut buf = CommandBuffer::new();
        buf.set_text_arena(true);
        buf.push_text("বাংলা", Vec2::ZERO, 12.0, Color::WHITE, false);
        buf.push(DrawCommand::ClipPop);
        buf.push_text("Second", Vec2::ZERO, 12.0, Color::WHITE, false);
        assert_eq!(buf.frame_text_stats().arena_texts, 2);
        assert_eq!(
            buf.render_commands()
                .filter_map(|(_, text)| text)
                .collect::<Vec<_>>(),
            vec!["বাংলা", "Second"]
        );
        assert!(matches!(&buf.commands()[0],DrawCommand::Text{text,..} if text=="বাংলা"));
        buf.insert(0, DrawCommand::ClipPop);
        let copy = buf.clone();
        assert_eq!(copy.commands(), buf.commands());
        buf.set_text_arena(false);
        buf.push_text("Owned", Vec2::ZERO, 12.0, Color::WHITE, false);
        assert!(matches!(&buf.commands()[4],DrawCommand::Text{text,..} if text=="Owned"));
        buf.clear();
        assert_eq!(buf.frame_text_stats().arena_capacity_bytes, 0);
        assert!(buf.is_empty());
    }

    #[test]
    fn clone_does_not_copy_scratch_accounting() {
        let mut buf = CommandBuffer::new();
        buf.push_text("A long label", Vec2::ZERO, 12.0, Color::WHITE, false);
        buf.clear();
        assert!(buf.scratch_text_capacity() > 0);
        let mut copy = buf.clone();
        assert_eq!(copy.scratch_text_capacity(), 0);
        copy.push_text("A", Vec2::ZERO, 12.0, Color::WHITE, false);
        copy.clear();
        assert_eq!(
            copy.scratch_text_capacity(),
            copy.text_scratch.iter().map(String::capacity).sum()
        );
        buf.set_text_recycling(false);
        assert_eq!(buf.text_scratch.capacity(), 0);
        assert_eq!(buf.borrowed_text_indices.capacity(), 0);
    }

    #[test]
    fn borrowed_text_reuses_frame_storage() {
        let mut buf = CommandBuffer::new();
        buf.push_text("Repeated label", Vec2::ZERO, 12.0, Color::WHITE, false);
        let DrawCommand::Text { text, .. } = &buf.commands()[0] else {
            panic!()
        };
        let ptr = text.as_ptr();
        buf.insert(0, DrawCommand::ClipPop);
        buf.clear();
        assert!(buf.scratch_text_capacity() >= 14);
        buf.push_text("Next label", Vec2::ZERO, 12.0, Color::WHITE, false);
        let DrawCommand::Text { text, .. } = &buf.commands()[0] else {
            panic!()
        };
        assert_eq!(ptr, text.as_ptr());
        assert_eq!(text, "Next label");
        buf.clear();
        buf.trim_scratch();
        assert_eq!(buf.scratch_text_capacity(), 0);
    }
}
