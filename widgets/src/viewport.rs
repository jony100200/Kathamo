//! Shared, allocation-free 2D viewport geometry. Scene and document ownership stay with the application.
use ui_core::{Rect, Vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportTransform {
    pub origin: Vec2,
    pub pan: Vec2,
    pub zoom: f32,
}

impl ViewportTransform {
    pub fn new(origin: Vec2, pan: Vec2, zoom: f32) -> Self {
        Self {
            origin: origin.safe(),
            pan: pan.safe(),
            zoom: if zoom.is_finite() && zoom > 0.0 {
                zoom
            } else {
                1.0
            },
        }
    }

    pub fn world_to_screen(self, point: Vec2) -> Vec2 {
        self.origin + (point + self.pan) * self.zoom
    }

    pub fn screen_to_world(self, point: Vec2) -> Vec2 {
        (point - self.origin) * (1.0 / self.zoom) - self.pan
    }

    pub fn world_rect(self, rect: Rect) -> Rect {
        Rect::from_min_max(
            self.screen_to_world(rect.min),
            self.screen_to_world(rect.max),
        )
    }

    pub fn zoom_at(&mut self, factor: f32, anchor: Vec2, min: f32, max: f32) {
        if !factor.is_finite()
            || factor <= 0.0
            || !anchor.x.is_finite()
            || !anchor.y.is_finite()
            || !min.is_finite()
            || !max.is_finite()
            || min <= 0.0
            || max < min
        {
            return;
        }
        let world = self.screen_to_world(anchor);
        let zoom = (self.zoom * factor).clamp(min, max);
        let pan = (anchor - self.origin) * (1.0 / zoom) - world;
        if pan.x.is_finite() && pan.y.is_finite() {
            self.zoom = zoom;
            self.pan = pan;
        }
    }

    pub fn pan_by(&mut self, delta: Vec2) {
        let next = self.pan + delta * (1.0 / self.zoom);
        if next.x.is_finite() && next.y.is_finite() {
            self.pan = next;
        }
    }

    /// Snap to a grid only when the nearest grid coordinate is within a screen-space tolerance.
    /// Axes are independent so a point can snap to a vertical or horizontal guide.
    pub fn snap(self, point: Vec2, spacing: f32, tolerance_px: f32) -> Vec2 {
        if !spacing.is_finite() || spacing <= 0.0 || !tolerance_px.is_finite() || tolerance_px < 0.0
        {
            return point;
        }
        let axis = |v: f32| {
            let nearest = (v / spacing).round() * spacing;
            if nearest.is_finite() && (nearest - v).abs() * self.zoom <= tolerance_px {
                nearest
            } else {
                v
            }
        };
        Vec2::new(axis(point.x), axis(point.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anchored_zoom_and_pan_preserve_mapping() {
        let mut t = ViewportTransform::new(Vec2::new(80.0, 30.0), Vec2::new(-10.0, 70.0), 2.0);
        let cursor = Vec2::new(325.0, 180.0);
        let world = t.screen_to_world(cursor);
        t.zoom_at(100.0, cursor, 0.05, 30.0);
        assert!((t.world_to_screen(world) - cursor).length() < 0.001);
        assert_eq!(t.zoom, 30.0);
        let before = t;
        t.zoom_at(f32::NAN, cursor, 0.05, 30.0);
        t.pan_by(Vec2::new(f32::INFINITY, 0.0));
        assert_eq!(t, before);
        t.pan_by(Vec2::new(9.0, -6.0));
        assert!((t.world_to_screen(world) - cursor - Vec2::new(9.0, -6.0)).length() < 0.001);
    }
    #[test]
    fn snapping_uses_screen_distance_and_handles_negative_grid() {
        let t = ViewportTransform::new(Vec2::ZERO, Vec2::ZERO, 2.0);
        assert_eq!(
            t.snap(Vec2::new(-9.0, 14.0), 10.0, 3.0),
            Vec2::new(-10.0, 14.0)
        );
        assert_eq!(t.snap(Vec2::new(9.0, 14.0), 0.0, 3.0), Vec2::new(9.0, 14.0));
    }
}
