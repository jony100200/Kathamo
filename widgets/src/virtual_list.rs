//! Fixed-height virtualized list with constant-time visible-range calculation.
//! Only visible/overscan rows request content; filtering is consumer-owned.
//! Features Android-style kinetic inertial fling physics.

use crate::theme::ThemePalette;
use ui_core::{CornerRadius, Rect, Stroke, Vec2};
use ui_render::{CommandBuffer, DrawCommand};

/// Shared fixed-row geometry for lists, grids and log views.
/// Double-precision offsets avoid losing row alignment in very long documents.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixedRows {
    pub count: usize,
    pub row_height: f64,
    pub viewport_height: f64,
    pub offset: f64,
}

impl FixedRows {
    pub fn new(count: usize, row_height: f64, viewport_height: f64, offset: f64) -> Self {
        let row_height = if row_height.is_finite() && row_height > 0.0 {
            row_height
        } else {
            1.0
        };
        let viewport_height = if viewport_height.is_finite() {
            viewport_height.max(0.0)
        } else {
            0.0
        };
        let mut rows = Self {
            count,
            row_height,
            viewport_height,
            offset: 0.0,
        };
        rows.offset = if offset.is_nan() {
            0.0
        } else {
            offset.clamp(0.0, rows.max_scroll())
        };
        rows
    }

    pub fn total_height(self) -> f64 {
        (self.count as f64 * self.row_height).min(f64::MAX)
    }

    pub fn max_scroll(self) -> f64 {
        (self.total_height() - self.viewport_height).max(0.0)
    }

    pub fn visible(self, overscan: usize) -> std::ops::Range<usize> {
        if self.count == 0 || self.viewport_height <= 0.0 {
            return 0..0;
        }
        let first = ((self.offset / self.row_height).floor() as usize).min(self.count);
        let end = (((self.offset + self.viewport_height) / self.row_height).ceil() as usize)
            .min(self.count);
        first.saturating_sub(overscan)..end.saturating_add(overscan).min(self.count)
    }

    pub fn row_y(self, index: usize) -> f32 {
        (index as f64 * self.row_height - self.offset) as f32
    }

    pub fn row_at(self, local_y: f64) -> Option<usize> {
        if !local_y.is_finite() || local_y < 0.0 || local_y >= self.viewport_height {
            return None;
        }
        let index = ((local_y + self.offset) / self.row_height).floor() as usize;
        (index < self.count).then_some(index)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VirtualListState {
    pub total_items: usize,
    pub item_height: f32,
    pub scroll_offset: f32,
    pub velocity: f32, // Android kinetic fling velocity
    pub selected_index: Option<usize>,
    pub filter_query: String,
}

impl Default for VirtualListState {
    fn default() -> Self {
        Self {
            total_items: 100_000,
            item_height: 32.0,
            scroll_offset: 0.0,
            velocity: 0.0,
            selected_index: Some(42),
            filter_query: String::new(),
        }
    }
}

impl VirtualListState {
    pub fn max_scroll(&self, viewport_height: f32) -> f32 {
        self.geometry(viewport_height)
            .max_scroll()
            .min(f32::MAX as f64) as f32
    }

    pub fn geometry(&self, viewport_height: f32) -> FixedRows {
        FixedRows::new(
            self.total_items,
            self.item_height as f64,
            viewport_height as f64,
            self.scroll_offset as f64,
        )
    }

    pub fn scroll_by(&mut self, delta: f32, viewport_height: f32) {
        let rows = self.geometry(viewport_height);
        let delta = if delta.is_finite() { delta as f64 } else { 0.0 };
        self.scroll_offset = (rows.offset + delta)
            .clamp(0.0, rows.max_scroll())
            .min(f32::MAX as f64) as f32;
    }

    /// Triggers an Android-style kinetic fling gesture.
    pub fn fling(&mut self, initial_velocity: f32) {
        self.velocity = if initial_velocity.is_finite() {
            initial_velocity.clamp(-3000.0, 3000.0)
        } else {
            0.0
        };
    }

    /// Advances inertial scrolling by elapsed seconds, independently of refresh rate.
    /// A bounded delta avoids giant jumps after a suspended or obscured window.
    pub fn tick_physics_elapsed(&mut self, viewport_height: f32, delta_seconds: f32) -> bool {
        if !delta_seconds.is_finite() || !self.velocity.is_finite() || self.velocity.abs() <= 0.5 {
            self.velocity = 0.0;
            return false;
        }
        let dt = delta_seconds.clamp(0.0, 0.25);
        if dt == 0.0 {
            return true;
        }
        let friction_per_second = -0.94_f32.ln() * 60.0;
        let next_velocity = self.velocity * (-friction_per_second * dt).exp();
        let distance = (self.velocity - next_velocity) / friction_per_second;
        let before = self.scroll_offset;
        self.scroll_by(distance, viewport_height);
        self.velocity = if (self.scroll_offset - before).abs() < 0.001 {
            0.0
        } else {
            next_velocity
        };
        if self.velocity.abs() <= 0.5 {
            self.velocity = 0.0;
        }
        self.velocity != 0.0
    }

    /// Compatibility helper for existing 60 Hz callers.
    pub fn tick_physics(&mut self, viewport_height: f32) -> bool {
        self.tick_physics_elapsed(viewport_height, 1.0 / 60.0)
    }

    /// Renders only visible rows in the viewport + 2 overscan rows.
    pub fn render<F>(
        &self,
        buf: &mut CommandBuffer,
        viewport: Rect,
        palette: &ThemePalette,
        get_item_text: F,
    ) where
        F: Fn(usize) -> String,
    {
        buf.push(DrawCommand::ClipPush { rect: viewport });

        // List background
        buf.push(DrawCommand::Rect {
            rect: viewport,
            fill: palette.surface,
            radius: CornerRadius::ZERO,
            stroke: Stroke::new(1.0, palette.border),
        });

        let view_h = viewport.height();
        let rows = self.geometry(view_h);
        for idx in rows.visible(1) {
            let y = viewport.min.y + rows.row_y(idx);
            let row_rect = Rect::from_min_size(
                Vec2::new(viewport.min.x, y),
                Vec2::new(viewport.width() - 8.0, rows.row_height as f32),
            );

            let is_sel = self.selected_index == Some(idx);
            let fill = if is_sel {
                palette.accent.with_alpha(40)
            } else if idx % 2 == 1 {
                palette.elevated.with_alpha(40)
            } else {
                ui_core::Color::TRANSPARENT
            };

            buf.push(DrawCommand::Rect {
                rect: row_rect,
                fill,
                radius: CornerRadius::same(4.0),
                stroke: if is_sel {
                    Stroke::new(1.0, palette.accent)
                } else {
                    Stroke::NONE
                },
            });

            buf.push(DrawCommand::Text {
                text: get_item_text(idx),
                pos: Vec2::new(row_rect.min.x + 12.0, row_rect.min.y + 8.0),
                size: 12.5,
                color: if is_sel {
                    palette.text
                } else {
                    palette.text_muted
                },
                strong: is_sel,
            });
        }

        // Scrollbar track & thumb
        let total_h = rows.total_height();
        if view_h > 0.0 && rows.max_scroll() > 0.0 {
            let thumb_h = ((view_h as f64 / total_h) * view_h as f64) as f32;
            let thumb_h = thumb_h.clamp(24.0_f32.min(view_h), view_h);
            let thumb_y =
                viewport.min.y + (rows.offset / rows.max_scroll()) as f32 * (view_h - thumb_h);
            let thumb_rect = Rect::from_min_size(
                Vec2::new(viewport.max.x - 6.0, thumb_y),
                Vec2::new(4.0, thumb_h),
            );
            buf.push(DrawCommand::Rect {
                rect: thumb_rect,
                fill: palette.text_muted.with_alpha(100),
                radius: CornerRadius::same(2.0),
                stroke: Stroke::NONE,
            });
        }

        buf.push(DrawCommand::ClipPop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn million_rows_have_bounded_range_and_precise_positions() {
        let rows = FixedRows::new(1_000_000, 32.0, 320.0, 31_999_683.0);
        assert_eq!(rows.visible(0), 999_990..1_000_000);
        assert_eq!(rows.row_y(999_990), 0.0);
        assert_eq!(rows.row_at(319.0), Some(999_999));
        assert_eq!(rows.visible(1).len(), 11);
    }

    #[test]
    fn first_overscan_row_and_invalid_geometry_are_safe() {
        let rows = FixedRows::new(10, 32.0, 64.0, 40.0);
        assert_eq!(rows.visible(1), 0..5);
        assert_eq!(rows.row_y(0), -40.0);
        assert_eq!(rows.row_y(1), -8.0);
        let rows = FixedRows::new(10, f64::NAN, 0.0, f64::NAN);
        assert!(rows.visible(1).is_empty());
        assert_eq!(rows.row_at(0.0), None);
    }

    #[test]
    fn virtual_list_calculates_bounds_for_100k_items() {
        let mut list = VirtualListState::default();
        assert_eq!(list.total_items, 100_000);
        let max_scroll = list.max_scroll(500.0);
        assert_eq!(max_scroll, 3_199_500.0);

        list.scroll_by(1000.0, 500.0);
        assert_eq!(list.scroll_offset, 1000.0);
    }

    #[test]
    fn kinetic_fling_is_refresh_rate_independent() {
        let mut sixty = VirtualListState::default();
        let mut one_twenty = VirtualListState::default();
        sixty.fling(750.0);
        one_twenty.fling(750.0);
        for _ in 0..60 {
            sixty.tick_physics_elapsed(600.0, 1.0 / 60.0);
        }
        for _ in 0..120 {
            one_twenty.tick_physics_elapsed(600.0, 1.0 / 120.0);
        }
        assert!((sixty.scroll_offset - one_twenty.scroll_offset).abs() < 0.2);
        assert!((sixty.velocity - one_twenty.velocity).abs() < 0.2);
    }

    #[test]
    fn kinetic_fling_physics_decelerates_smoothly() {
        let mut list = VirtualListState::default();
        list.fling(500.0);
        assert_eq!(list.velocity, 500.0);

        let still_moving = list.tick_physics(600.0);
        assert!(still_moving);
        assert!(list.velocity < 500.0);
        assert!(list.scroll_offset > 0.0);
    }
}
