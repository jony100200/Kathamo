//! Reusable CanvasHost supporting application-owned GPU textures, 2D/3D viewports,
//! camera pan/zoom transformations, coordinate mapping, and input delegation.

use crate::viewport::ViewportTransform;

use crate::theme::ThemePalette;
use ui_core::{Color, CornerRadius, Rect, Stroke, Vec2};
use ui_platform::{Key, Modifiers, PointerButton, PointerState};
use ui_render::{CommandBuffer, DrawCommand};

/// Active creative tool within the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasTool {
    #[default]
    Select,
    Pan,
    Brush,
    Eraser,
    ShapeRect,
    Eyedropper,
}

/// A freehand or vector stroke rendered onto a 2D canvas layer.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasStroke {
    pub points: Vec<Vec2>, // World coordinates
    pub color: Color,
    pub width: f32,
    pub is_eraser: bool,
}

/// Canvas hosting kind: 2D vector/layer canvas, or external 3D/video texture viewport.
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasHostKind {
    /// 2D multi-layer creative canvas with strokes and shapes.
    Creative2D {
        strokes: Vec<CanvasStroke>,
        active_stroke: Option<CanvasStroke>,
    },
    /// External application-owned GPU framebuffer or video texture surface.
    ExternalTexture {
        texture_id: u64,
        resolution: (u32, u32),
        uv_rect: Rect,
    },
}

impl Default for CanvasHostKind {
    fn default() -> Self {
        Self::Creative2D {
            strokes: Vec::new(),
            active_stroke: None,
        }
    }
}

/// Move stroke payloads between the canvas and history without cloning point arrays.
#[derive(Debug)]
struct StrokeEdit {
    index: usize,
    stroke: Option<CanvasStroke>,
    points_address: usize,
    points_len: usize,
}
impl ui_core::ReversibleEdit<Vec<CanvasStroke>> for StrokeEdit {
    fn toggle(&mut self, strokes: &mut Vec<CanvasStroke>) {
        if let Some(stroke) = self.stroke.take() {
            strokes.insert(self.index, stroke);
        } else {
            self.stroke = Some(strokes.remove(self.index));
        }
    }
}

#[derive(Debug)]
pub struct StrokeHistory {
    inner: ui_core::TransactionHistory<StrokeEdit>,
}
impl StrokeHistory {
    pub fn new(limit: usize) -> Self {
        Self {
            inner: ui_core::TransactionHistory::new(limit),
        }
    }
    pub fn undo(&mut self, host: &mut CanvasHost) -> bool {
        if let CanvasHostKind::Creative2D {
            strokes,
            active_stroke,
        } = &mut host.kind
        {
            if active_stroke.is_some() {
                return false;
            }
            let Some(edit) = self.inner.next_undo().and_then(|group| group.last()) else {
                return false;
            };
            if strokes.len().checked_sub(1) != Some(edit.index)
                || !strokes.last().is_some_and(|s| {
                    s.points.as_ptr() as usize == edit.points_address
                        && s.points.len() == edit.points_len
                })
            {
                self.clear();
                return false;
            }
            self.inner.undo(strokes)
        } else {
            false
        }
    }
    pub fn redo(&mut self, host: &mut CanvasHost) -> bool {
        if let CanvasHostKind::Creative2D {
            strokes,
            active_stroke,
        } = &mut host.kind
        {
            if active_stroke.is_some() {
                return false;
            }
            let Some(edit) = self.inner.next_redo().and_then(|group| group.first()) else {
                return false;
            };
            if strokes.len() != edit.index {
                self.clear();
                return false;
            }
            self.inner.redo(strokes)
        } else {
            false
        }
    }
    /// Standard editing shortcuts; unrelated keys remain available to the host.
    pub fn handle_key_down(
        &mut self,
        host: &mut CanvasHost,
        key: Key,
        modifiers: Modifiers,
    ) -> bool {
        if modifiers.alt || !(modifiers.ctrl || modifiers.command) {
            return false;
        }
        match key {
            Key::Character('z' | 'Z') if modifiers.shift => self.redo(host),
            Key::Character('z' | 'Z') => self.undo(host),
            Key::Character('y' | 'Y') if !modifiers.shift => self.redo(host),
            _ => false,
        }
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }
}

/// Reusable workstation viewport host.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasHost {
    pub pan: Vec2,
    pub zoom: f32,
    pub active_tool: CanvasTool,
    pub brush_size: f32,
    pub brush_color: Color,
    pub kind: CanvasHostKind,
    pub show_grid: bool,
    pub show_checkerboard: bool,
    pub is_panning: bool,
}

impl Default for CanvasHost {
    fn default() -> Self {
        Self {
            pan: Vec2::new(120.0, 120.0),
            zoom: 1.0,
            active_tool: CanvasTool::Select,
            brush_size: 14.0,
            brush_color: Color::rgb(70, 140, 245),
            kind: CanvasHostKind::default(),
            show_grid: true,
            show_checkerboard: true,
            is_panning: false,
        }
    }
}

impl CanvasHost {
    pub fn new_2d() -> Self {
        Self::default()
    }

    pub fn new_texture_host(texture_id: u64, resolution: (u32, u32)) -> Self {
        Self {
            kind: CanvasHostKind::ExternalTexture {
                texture_id,
                resolution,
                uv_rect: Rect::from_min_max(Vec2::ZERO, Vec2::new(1.0, 1.0)),
            },
            pan: Vec2::ZERO,
            show_grid: false,
            show_checkerboard: false,
            ..Default::default()
        }
    }

    /// Transforms world coordinates to screen viewport coordinates.
    pub fn transform(&self, viewport_origin: Vec2) -> ViewportTransform {
        ViewportTransform::new(viewport_origin, self.pan, self.zoom)
    }

    pub fn world_to_screen(&self, world: Vec2, viewport_origin: Vec2) -> Vec2 {
        self.transform(viewport_origin).world_to_screen(world)
    }

    pub fn screen_to_world(&self, screen: Vec2, viewport_origin: Vec2) -> Vec2 {
        self.transform(viewport_origin).screen_to_world(screen)
    }

    pub fn zoom_at(&mut self, factor: f32, anchor_screen: Vec2, viewport_origin: Vec2) {
        let mut transform = self.transform(viewport_origin);
        transform.zoom_at(factor, anchor_screen, 0.05, 30.0);
        self.pan = transform.pan;
        self.zoom = transform.zoom;
    }

    pub fn pan_by(&mut self, delta_screen: Vec2) {
        let mut transform = self.transform(Vec2::ZERO);
        transform.pan_by(delta_screen);
        self.pan = transform.pan;
        self.zoom = transform.zoom;
    }

    /// Resets pan and zoom to default origin.
    pub fn reset_view(&mut self) {
        self.pan = Vec2::new(100.0, 100.0);
        self.zoom = 1.0;
    }

    /// Clears all strokes on a 2D canvas.
    pub fn clear_strokes(&mut self) {
        if let CanvasHostKind::Creative2D {
            strokes,
            active_stroke,
        } = &mut self.kind
        {
            strokes.clear();
            *active_stroke = None;
        }
    }

    /// Handles pointer press events.
    pub fn handle_mouse_down(&mut self, pos: Vec2, button: PointerButton, viewport: Rect) {
        if !viewport.contains(pos) {
            return;
        }

        if button == PointerButton::Middle
            || (button == PointerButton::Primary && self.active_tool == CanvasTool::Pan)
        {
            self.is_panning = true;
            return;
        }

        if button == PointerButton::Primary {
            let world_pos = self.screen_to_world(pos, viewport.min);
            match self.active_tool {
                CanvasTool::Brush | CanvasTool::Eraser => {
                    if let CanvasHostKind::Creative2D { active_stroke, .. } = &mut self.kind {
                        *active_stroke = Some(CanvasStroke {
                            points: vec![world_pos],
                            color: if self.active_tool == CanvasTool::Eraser {
                                Color::TRANSPARENT
                            } else {
                                self.brush_color
                            },
                            width: self.brush_size,
                            is_eraser: self.active_tool == CanvasTool::Eraser,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// Handles pointer movement and active drawing/panning.
    pub fn handle_mouse_move(
        &mut self,
        pos: Vec2,
        delta: Vec2,
        viewport: Rect,
        ptr: &PointerState,
    ) {
        if self.is_panning
            || ptr.middle_down
            || (ptr.primary_down && self.active_tool == CanvasTool::Pan)
        {
            self.pan_by(delta);
            return;
        }

        if ptr.primary_down
            && (self.active_tool == CanvasTool::Brush || self.active_tool == CanvasTool::Eraser)
        {
            let world_pos = self.screen_to_world(pos, viewport.min);
            let zoom = self.transform(viewport.min).zoom;
            if let CanvasHostKind::Creative2D { active_stroke, .. } = &mut self.kind {
                if let Some(stroke) = active_stroke {
                    if stroke
                        .points
                        .last()
                        .map_or(true, |&last| (last - world_pos).length() * zoom >= 2.0)
                    {
                        stroke.points.push(world_pos);
                    }
                }
            }
        }
    }

    /// Cancel an active gesture without committing a partial brush stroke.
    pub fn cancel_pointer(&mut self) {
        self.is_panning = false;
        if let CanvasHostKind::Creative2D { active_stroke, .. } = &mut self.kind {
            *active_stroke = None;
        }
    }

    /// Handles pointer release events, committing strokes.
    pub fn handle_mouse_up(&mut self, pos: Vec2, button: PointerButton) {
        self.finish_pointer(pos, button, None);
    }

    /// Optional delta history path; the caller owns the history for this canvas.
    /// Clear history if externally replacing or structurally editing its strokes.
    pub fn handle_mouse_up_with_history(
        &mut self,
        pos: Vec2,
        button: PointerButton,
        history: &mut StrokeHistory,
    ) {
        self.finish_pointer(pos, button, Some(history));
    }

    fn finish_pointer(
        &mut self,
        _pos: Vec2,
        button: PointerButton,
        history: Option<&mut StrokeHistory>,
    ) {
        if button == PointerButton::Middle || button == PointerButton::Primary {
            self.is_panning = false;
        }
        if button == PointerButton::Primary {
            if let CanvasHostKind::Creative2D {
                strokes,
                active_stroke,
            } = &mut self.kind
            {
                if let Some(stroke) = active_stroke.take().filter(|s| !s.points.is_empty()) {
                    if let Some(history) = history {
                        let index = strokes.len();
                        history.inner.execute(
                            strokes,
                            vec![StrokeEdit {
                                index,
                                points_address: stroke.points.as_ptr() as usize,
                                points_len: stroke.points.len(),
                                stroke: Some(stroke),
                            }],
                        );
                    } else {
                        strokes.push(stroke);
                    }
                }
            }
        }
    }

    /// Handles scroll wheel zooming.
    pub fn handle_scroll(&mut self, delta: Vec2, cursor_pos: Vec2, viewport: Rect) {
        if !delta.y.is_finite() || delta.y == 0.0 {
            return;
        }
        let factor = 1.12_f32.powf(delta.y.clamp(-20.0, 20.0));
        let origin = if matches!(self.kind, CanvasHostKind::ExternalTexture { .. }) {
            viewport.center()
        } else {
            viewport.min
        };
        self.zoom_at(factor, cursor_pos, origin);
    }

    /// Shared fitted image quad for drawing and picking. Texture coordinates
    /// remain application-owned (including any cropped UV rectangle).
    pub fn texture_rect(&self, viewport: Rect) -> Option<Rect> {
        let CanvasHostKind::ExternalTexture { resolution, .. } = &self.kind else {
            return None;
        };
        if viewport.width() <= 0.0
            || viewport.height() <= 0.0
            || resolution.0 == 0
            || resolution.1 == 0
        {
            return None;
        }
        let source = Vec2::new(resolution.0 as f32, resolution.1 as f32);
        let fit = (viewport.width() / source.x).min(viewport.height() / source.y) * 0.96;
        let transform = self.transform(viewport.center());
        let half = source * (fit * transform.zoom * 0.5);
        let center = transform.world_to_screen(Vec2::ZERO);
        Some(Rect::from_min_max(center - half, center + half))
    }

    pub fn screen_to_texture_uv(&self, point: Vec2, viewport: Rect) -> Option<Vec2> {
        let CanvasHostKind::ExternalTexture { uv_rect, .. } = &self.kind else {
            return None;
        };
        let quad = self.texture_rect(viewport)?;
        if !viewport.contains(point)
            || !quad.contains(point)
            || quad.width() <= 0.0
            || quad.height() <= 0.0
        {
            return None;
        }
        let p = point - quad.min;
        Some(
            uv_rect.min
                + Vec2::new(
                    p.x / quad.width() * uv_rect.width(),
                    p.y / quad.height() * uv_rect.height(),
                ),
        )
    }

    /// Renders the complete canvas host into the draw command buffer.
    pub fn render(&self, buf: &mut CommandBuffer, viewport: Rect, palette: &ThemePalette) {
        buf.push(DrawCommand::ClipPush { rect: viewport });

        // Base canvas background
        buf.push(DrawCommand::Rect {
            rect: viewport,
            fill: palette.canvas,
            radius: CornerRadius::ZERO,
            stroke: Stroke::NONE,
        });

        // Checkerboard transparency background
        if self.show_checkerboard {
            let check_size = (20.0 * self.zoom).clamp(8.0, 60.0);
            let offset_x = (self.pan.x * self.zoom).rem_euclid(check_size * 2.0);
            let offset_y = (self.pan.y * self.zoom).rem_euclid(check_size * 2.0);
            let check_dark = palette.surface.with_alpha(40);

            let mut y = viewport.min.y + offset_y - check_size * 2.0;
            let mut row_even = false;
            while y < viewport.max.y {
                let mut x = viewport.min.x + offset_x - check_size * 2.0;
                let mut col_even = row_even;
                while x < viewport.max.x {
                    if col_even {
                        let check_rect =
                            Rect::from_min_size(Vec2::new(x, y), Vec2::new(check_size, check_size));
                        if let Some(clipped) = check_rect.intersect(viewport) {
                            buf.push(DrawCommand::Rect {
                                rect: clipped,
                                fill: check_dark,
                                radius: CornerRadius::ZERO,
                                stroke: Stroke::NONE,
                            });
                        }
                    }
                    col_even = !col_even;
                    x += check_size;
                }
                row_even = !row_even;
                y += check_size;
            }
        }

        // Adaptive spatial grid
        if self.show_grid {
            let grid_size = 40.0 * self.zoom;
            if grid_size > 8.0 {
                let offset_x = (self.pan.x * self.zoom).rem_euclid(grid_size);
                let offset_y = (self.pan.y * self.zoom).rem_euclid(grid_size);
                let grid_stroke = Stroke::new(1.0, palette.border.with_alpha(35));

                let mut x = viewport.min.x + offset_x;
                while x < viewport.max.x {
                    buf.push(DrawCommand::Line {
                        start: Vec2::new(x, viewport.min.y),
                        end: Vec2::new(x, viewport.max.y),
                        stroke: grid_stroke,
                    });
                    x += grid_size;
                }

                let mut y = viewport.min.y + offset_y;
                while y < viewport.max.y {
                    buf.push(DrawCommand::Line {
                        start: Vec2::new(viewport.min.x, y),
                        end: Vec2::new(viewport.max.x, y),
                        stroke: grid_stroke,
                    });
                    y += grid_size;
                }
            }
        }

        // Render hosted content
        match &self.kind {
            CanvasHostKind::Creative2D {
                strokes,
                active_stroke,
            } => {
                // Committed strokes
                for stroke in strokes {
                    self.render_stroke(buf, stroke, viewport);
                }
                // In-progress stroke
                if let Some(stroke) = active_stroke {
                    self.render_stroke(buf, stroke, viewport);
                }
            }
            CanvasHostKind::ExternalTexture {
                texture_id,
                resolution: _,
                uv_rect,
            } => {
                if let Some(quad) = self
                    .texture_rect(viewport)
                    .filter(|quad| viewport.intersects(*quad))
                {
                    buf.push(DrawCommand::Image {
                        rect: quad,
                        texture_id: *texture_id,
                        uv_rect: *uv_rect,
                        tint: Color::WHITE,
                    });
                    buf.push(DrawCommand::Rect {
                        rect: quad,
                        fill: Color::TRANSPARENT,
                        radius: CornerRadius::ZERO,
                        stroke: Stroke::new(1.5, palette.accent),
                    });
                }
            }
        }

        // Canvas HUD: zoom level and active tool indicator
        let hud_w = 170.0;
        let hud_rect = Rect::from_min_size(
            Vec2::new(viewport.max.x - hud_w - 12.0, viewport.max.y - 36.0),
            Vec2::new(hud_w, 28.0),
        );
        buf.push(DrawCommand::Rect {
            rect: hud_rect,
            fill: palette.surface.with_alpha(220),
            radius: CornerRadius::same(6.0),
            stroke: Stroke::new(1.0, palette.border),
        });
        buf.push(DrawCommand::Text {
            text: format!("Zoom: {:.0}% | {:?}", self.zoom * 100.0, self.active_tool),
            pos: Vec2::new(hud_rect.min.x + 10.0, hud_rect.min.y + 7.0),
            size: 11.5,
            color: palette.text,
            strong: true,
        });

        buf.push(DrawCommand::ClipPop);
    }

    fn render_stroke(&self, buf: &mut CommandBuffer, stroke: &CanvasStroke, viewport: Rect) {
        if stroke.points.is_empty() {
            return;
        }
        let transform = self.transform(viewport.min);

        let stroke_w = (stroke.width * self.zoom).clamp(1.0, 100.0);
        let color = if stroke.is_eraser {
            Color::BLACK.with_alpha(180)
        } else {
            stroke.color
        };

        let clip = viewport.expand(stroke_w * 0.5 + 2.0);
        if stroke.points.len() == 1 {
            let p = transform.world_to_screen(stroke.points[0]);
            if clip.contains(p) {
                buf.push(DrawCommand::Rect {
                    rect: Rect::from_min_size(
                        p - Vec2::splat(stroke_w * 0.5),
                        Vec2::splat(stroke_w),
                    ),
                    fill: color,
                    radius: CornerRadius::same(stroke_w * 0.5),
                    stroke: Stroke::NONE,
                });
            }
            return;
        }
        for w in stroke.points.windows(2) {
            let p0 = transform.world_to_screen(w[0]);
            let p1 = transform.world_to_screen(w[1]);
            if !clip.intersects(Rect::from_min_max(p0, p1)) {
                continue;
            }
            buf.push(DrawCommand::Line {
                start: p0,
                end: p1,
                stroke: Stroke::new(stroke_w, color),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_themes::ThemePalette;

    #[test]
    fn texture_pick_matches_fitted_and_zoomed_quad() {
        let mut host = CanvasHost::new_texture_host(1, (1920, 1080));
        let viewport = Rect::from_min_size(Vec2::new(30.0, 40.0), Vec2::new(800.0, 600.0));
        let center = viewport.center();
        assert!(
            (host.screen_to_texture_uv(center, viewport).unwrap() - Vec2::splat(0.5)).length()
                < 0.00001
        );
        assert_eq!(host.screen_to_texture_uv(viewport.min, viewport), None);
        let anchor = center + Vec2::new(100.0, 50.0);
        let uv = host.screen_to_texture_uv(anchor, viewport).unwrap();
        host.handle_scroll(Vec2::new(0.0, 3.0), anchor, viewport);
        assert!((host.screen_to_texture_uv(anchor, viewport).unwrap() - uv).length() < 0.0001);
        let before = host.clone();
        host.handle_scroll(Vec2::ZERO, anchor, viewport);
        assert_eq!(host, before);
    }

    #[test]
    fn single_click_stroke_and_offscreen_segments() {
        let mut host = CanvasHost::new_2d();
        host.pan = Vec2::ZERO;
        host.show_grid = false;
        host.show_checkerboard = false;
        host.active_tool = CanvasTool::Brush;
        let viewport = Rect::from_min_size(Vec2::ZERO, Vec2::new(400.0, 300.0));
        host.handle_mouse_down(Vec2::new(30.0, 30.0), PointerButton::Primary, viewport);
        host.handle_mouse_up(Vec2::new(30.0, 30.0), PointerButton::Primary);
        let CanvasHostKind::Creative2D { strokes, .. } = &mut host.kind else {
            panic!()
        };
        assert_eq!(strokes.len(), 1);
        strokes.push(CanvasStroke {
            points: (0..100_000)
                .map(|i| Vec2::new(1000.0 + i as f32, 1000.0))
                .collect(),
            color: Color::WHITE,
            width: 2.0,
            is_eraser: false,
        });
        let mut buf = CommandBuffer::new();
        host.render(&mut buf, viewport, &ThemePalette::dark());
        assert!(buf.len() < 10);
        assert!(buf
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, DrawCommand::Rect { fill, .. } if *fill == host.brush_color)));
    }

    #[test]
    fn stroke_history_rejects_removed_or_replaced_stroke() {
        let mut host = CanvasHost::new_2d();
        let mut history = StrokeHistory::new(5);
        if let CanvasHostKind::Creative2D { active_stroke, .. } = &mut host.kind {
            *active_stroke = Some(CanvasStroke {
                points: vec![Vec2::ZERO; 10],
                color: Color::WHITE,
                width: 2.0,
                is_eraser: false,
            });
        }
        host.handle_mouse_up_with_history(Vec2::ZERO, PointerButton::Primary, &mut history);
        if let CanvasHostKind::Creative2D { strokes, .. } = &mut host.kind {
            strokes.clear();
        }
        assert!(!history.undo(&mut host));
        assert!(!history.redo(&mut host));
    }

    #[test]
    fn stroke_delta_undo_redo_moves_points_without_clone() {
        let mut host = CanvasHost::new_2d();
        let mut history = StrokeHistory::new(5);
        let points = vec![Vec2::ZERO; 100_000];
        let ptr = points.as_ptr();
        if let CanvasHostKind::Creative2D { active_stroke, .. } = &mut host.kind {
            *active_stroke = Some(CanvasStroke {
                points,
                color: Color::WHITE,
                width: 2.0,
                is_eraser: false,
            });
        }
        host.handle_mouse_up_with_history(Vec2::ZERO, PointerButton::Primary, &mut history);
        assert!(history.undo(&mut host));
        assert!(history.redo(&mut host));
        let CanvasHostKind::Creative2D { strokes, .. } = &host.kind else {
            panic!()
        };
        assert_eq!(strokes[0].points.as_ptr(), ptr);
    }

    #[test]
    fn test_canvas_coordinate_transforms() {
        let mut host = CanvasHost::new_2d();
        host.pan = Vec2::new(100.0, 50.0);
        host.zoom = 2.0;

        let origin = Vec2::new(20.0, 30.0);
        let world_pt = Vec2::new(50.0, 40.0);

        let screen_pt = host.world_to_screen(world_pt, origin);
        let recovered_world = host.screen_to_world(screen_pt, origin);

        assert!((world_pt.x - recovered_world.x).abs() < 1e-4);
        assert!((world_pt.y - recovered_world.y).abs() < 1e-4);
    }

    #[test]
    fn test_canvas_pan_and_zoom() {
        let mut host = CanvasHost::new_2d();
        let viewport = Rect::from_min_size(Vec2::ZERO, Vec2::new(800.0, 600.0));

        let ptr = PointerState::default();

        // Pan delta
        host.handle_mouse_move(
            Vec2::new(100.0, 100.0),
            Vec2::new(10.0, -5.0),
            viewport,
            &ptr,
        );
        // Pan only changes if space is down or middle click is dragging
        host.is_panning = true;
        host.handle_mouse_move(
            Vec2::new(100.0, 100.0),
            Vec2::new(10.0, -5.0),
            viewport,
            &ptr,
        );
        assert_eq!(host.pan, Vec2::new(130.0, 115.0));

        // Zoom at point
        let prev_zoom = host.zoom;
        host.handle_scroll(Vec2::new(0.0, 1.0), Vec2::new(400.0, 300.0), viewport);
        assert!(host.zoom > prev_zoom, "Scroll up should zoom in");
    }

    #[test]
    fn test_canvas_drawing_records_strokes() {
        let mut host = CanvasHost::new_2d();
        host.active_tool = CanvasTool::Brush;
        let viewport = Rect::from_min_size(Vec2::ZERO, Vec2::new(600.0, 400.0));

        host.handle_mouse_down(Vec2::new(100.0, 100.0), PointerButton::Primary, viewport);
        if let CanvasHostKind::Creative2D {
            ref active_stroke, ..
        } = host.kind
        {
            assert!(active_stroke.is_some());
        }

        let ptr = PointerState {
            primary_down: true,
            ..Default::default()
        };
        host.handle_mouse_move(
            Vec2::new(110.0, 105.0),
            Vec2::new(10.0, 5.0),
            viewport,
            &ptr,
        );
        if let CanvasHostKind::Creative2D {
            ref active_stroke, ..
        } = host.kind
        {
            assert_eq!(active_stroke.as_ref().unwrap().points.len(), 2);
        }

        host.handle_mouse_up(Vec2::new(110.0, 105.0), PointerButton::Primary);
        if let CanvasHostKind::Creative2D {
            ref strokes,
            ref active_stroke,
        } = host.kind
        {
            assert!(active_stroke.is_none());
            assert_eq!(strokes.len(), 1);
            assert_eq!(strokes[0].points.len(), 2);
        }
    }

    #[test]
    fn test_canvas_render_emits_commands() {
        let host = CanvasHost::new_texture_host(42, (1920, 1080));
        let mut buf = CommandBuffer::new();
        let palette = ThemePalette::dark();
        let viewport = Rect::from_min_size(Vec2::ZERO, Vec2::new(800.0, 600.0));

        host.render(&mut buf, viewport, &palette);
        assert!(!buf.commands().is_empty());

        let has_image = buf
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, DrawCommand::Image { texture_id: 42, .. }));
        assert!(
            has_image,
            "CanvasHost texture kind must emit DrawCommand::Image"
        );
    }
}
