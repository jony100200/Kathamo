//! Optional retained triangle geometry for fast vector previews. Tessellation
//! is performed once on CPU; wgpu renders the triangles directly. This mode
//! intentionally uses solid paint and single-sample edges; raster assets remain
//! the antialiased/gradient quality path.
use crate::{FillRule, PathError, VectorElement, VectorPath, VectorPoint, VectorTransform};
use lyon_tessellation::geometry_builder::simple_builder;
use lyon_tessellation::path::{
    math::{point, Point},
    Path,
};
use lyon_tessellation::{FillOptions, FillRule as LyonRule, FillTessellator, VertexBuffers};
use std::sync::Arc;
use ui_core::{Rect, Vec2};

#[derive(Debug, PartialEq)]
struct MeshData {
    points: Vec<Vec2>,
    indices: Vec<u16>,
    bounds: Rect,
}
#[derive(Debug, Clone, PartialEq)]
pub struct VectorMesh(Arc<MeshData>);
impl VectorMesh {
    pub fn prepare(path: &VectorPath, tolerance: f32) -> Result<Self, PathError> {
        if !(0.025..=10.0).contains(&tolerance) || path.elements().len() > 4096 {
            return Err(PathError::InvalidGeometry);
        }
        let mut b = Path::builder();
        let mut open = false;
        let p = |v: VectorPoint| point(v.x as f32, v.y as f32);
        for &el in path.elements() {
            match el {
                VectorElement::MoveTo(v) => {
                    if open {
                        b.end(true);
                    }
                    b.begin(p(v));
                    open = true;
                }
                VectorElement::LineTo(v) => {
                    b.line_to(p(v));
                }
                VectorElement::QuadTo(a, v) => {
                    b.quadratic_bezier_to(p(a), p(v));
                }
                VectorElement::CurveTo(a, c, v) => {
                    b.cubic_bezier_to(p(a), p(c), p(v));
                }
                VectorElement::ClosePath => {
                    b.end(true);
                    open = false;
                }
            }
        }
        if open {
            b.end(true);
        }
        let shape = b.build();
        let rule = match path.fill_rule() {
            FillRule::NonZero => LyonRule::NonZero,
            FillRule::EvenOdd => LyonRule::EvenOdd,
        };
        let mut geometry: VertexBuffers<Point, u16> = VertexBuffers::new();
        FillTessellator::new()
            .tessellate_path(
                &shape,
                &FillOptions::tolerance(tolerance).with_fill_rule(rule),
                &mut simple_builder(&mut geometry),
            )
            .map_err(|_| PathError::InvalidGeometry)?;
        if geometry.vertices.is_empty()
            || geometry.indices.is_empty()
            || geometry.vertices.len() > 32768
            || geometry.indices.len() > 196608
        {
            return Err(PathError::InvalidGeometry);
        }
        let points: Vec<Vec2> = geometry
            .vertices
            .iter()
            .map(|v| Vec2::new(v.x, v.y))
            .collect();
        if points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err(PathError::InvalidGeometry);
        }
        let mut min = points[0];
        let mut max = min;
        for p in &points {
            min = Vec2::new(min.x.min(p.x), min.y.min(p.y));
            max = Vec2::new(max.x.max(p.x), max.y.max(p.y));
        }
        Ok(Self(Arc::new(MeshData {
            points,
            indices: geometry.indices,
            bounds: Rect::from_min_max(min, max),
        })))
    }
    pub fn points(&self) -> &[Vec2] {
        &self.0.points
    }
    pub fn indices(&self) -> &[u16] {
        &self.0.indices
    }
    pub fn bounds(&self) -> Rect {
        self.0.bounds
    }
    pub(crate) fn transform_bounds(&self, t: VectorTransform) -> Option<Rect> {
        let b = self.bounds();
        crate::AffineImage::new(b, t).ok().map(|q| q.bounds())
    }
    pub(crate) fn map(t: VectorTransform, p: Vec2) -> Vec2 {
        let v = t * VectorPoint::new(p.x as f64, p.y as f64);
        Vec2::new(v.x as f32, v.y as f32)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hole_and_fill_rule_area() {
        for (rule, expected) in [(FillRule::EvenOdd, 800.0), (FillRule::NonZero, 900.0)] {
            let path =
                VectorPath::from_svg_path("M0 0 H30 V30 H0 Z M10 10 H20 V20 H10 Z", rule).unwrap();
            let mesh = VectorMesh::prepare(&path, 0.1).unwrap();
            let area: f32 = mesh
                .indices()
                .as_chunks::<3>().0.iter()
                .map(|t| {
                    let a = mesh.points()[t[0] as usize];
                    let b = mesh.points()[t[1] as usize];
                    let c = mesh.points()[t[2] as usize];
                    ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() * 0.5
                })
                .sum();
            assert!((area - expected).abs() < 0.01);
        }
    }
}
