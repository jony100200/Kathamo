//! Compact affine image geometry shared by both rendering backends. The image
//! cache stays in local coordinates; changing the pose does not regenerate pixels.
use crate::{PathError, VectorPoint, VectorTransform};
use ui_core::{Rect, Vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AffineImage {
    corners: [Vec2; 4],
}
impl AffineImage {
    pub fn new(rect: Rect, transform: VectorTransform) -> Result<Self, PathError> {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return Err(PathError::InvalidSize);
        }
        let map = |p: Vec2| {
            let p = transform * VectorPoint::new(p.x as f64, p.y as f64);
            Vec2::new(p.x as f32, p.y as f32)
        };
        let a = map(rect.min);
        let b = map(Vec2::new(rect.max.x, rect.min.y));
        let d = map(Vec2::new(rect.min.x, rect.max.y));
        let c = b + d - a;
        let corners = [a, b, c, d];
        if corners
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite() || p.x.abs() > 1.0e7 || p.y.abs() > 1.0e7)
        {
            return Err(PathError::InvalidTransform);
        }
        let quad = Self { corners };
        if quad.inverse().is_none() {
            return Err(PathError::InvalidTransform);
        }
        Ok(quad)
    }
    pub fn corners(self) -> [Vec2; 4] {
        self.corners
    }
    pub fn bounds(self) -> Rect {
        let mut min = self.corners[0];
        let mut max = min;
        for p in self.corners.iter().skip(1) {
            min = Vec2::new(min.x.min(p.x), min.y.min(p.y));
            max = Vec2::new(max.x.max(p.x), max.y.max(p.y));
        }
        Rect::from_min_max(min, max)
    }
    pub(crate) fn inverse(self) -> Option<VectorTransform> {
        let [a, b, _, d] = self.corners;
        let u = b - a;
        let v = d - a;
        let t = VectorTransform::new([
            u.x as f64, u.y as f64, v.x as f64, v.y as f64, a.x as f64, a.y as f64,
        ]);
        if t.determinant().abs() <= 1.0e-8 {
            return None;
        }
        Some(t.inverse())
    }
    /// Pointer position in image-normalized coordinates, using the displayed pose.
    pub fn uv_at(self, point: Vec2) -> Option<Vec2> {
        let p = self.inverse()? * VectorPoint::new(point.x as f64, point.y as f64);
        if (0.0..1.0).contains(&p.x) && (0.0..1.0).contains(&p.y) {
            Some(Vec2::new(p.x as f32, p.y as f32))
        } else {
            None
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverse_and_rotation() {
        let r = Rect::from_min_size(Vec2::ZERO, Vec2::new(40., 20.));
        let a = AffineImage::new(
            r,
            VectorTransform::translate((30., 10.))
                * VectorTransform::rotate(std::f64::consts::FRAC_PI_2),
        )
        .unwrap();
        let uv = a.uv_at(Vec2::new(20., 30.)).unwrap();
        assert!((uv.x - 0.5).abs() < 1e-6 && (uv.y - 0.5).abs() < 1e-6);
        assert!(a.uv_at(Vec2::new(5., 5.)).is_none());
        assert!(AffineImage::new(r, VectorTransform::scale(0.)).is_err());
    }
}
