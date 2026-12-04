//! Retained vector geometry: shared curve math for rendering and pointer hit tests.
//! Applications own editable source elements and replace a prepared path on edits.
use crate::vector_asset::valid_raster_size;
use crate::{vector_paint::VectorPaint, VectorFrame};
pub use kurbo::{Affine as VectorTransform, PathEl as VectorElement, Point as VectorPoint};
use kurbo::{BezPath, Shape};
pub use kurbo::{Cap as VectorCap, Join as VectorJoin, Stroke as VectorStroke};
use resvg::tiny_skia;
#[cfg(test)]
use std::sync::Arc;
use ui_core::{Color, Vec2};

const MAX_ELEMENTS: usize = 16_384;
const MAX_COORD: f64 = 1.0e7;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    InvalidGeometry,
    InvalidPaint,
    InvalidStroke,
    InvalidTransform,
    InvalidSize,
    Allocation,
}
impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Vector path: {:?}", self)
    }
}
impl std::error::Error for PathError {}
fn valid(p: VectorPoint) -> bool {
    p.x.abs() <= MAX_COORD && p.y.abs() <= MAX_COORD
}
fn valid_transform(t: VectorTransform) -> bool {
    t.as_coeffs()
        .iter()
        .all(|v| v.is_finite() && v.abs() <= MAX_COORD)
        && t.determinant().abs() > 1e-12
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathRasterSpec {
    pub width: u32,
    pub height: u32,
    /// Maps local path coordinates into physical raster pixels.
    pub transform: VectorTransform,
    pub color: Color,
}
/// Prepared fill geometry. Open subpaths close implicitly, matching SVG fill semantics.
/// Cache retains one raster; callers can reuse geometry and transform it without reparsing.
pub struct VectorPath {
    source: BezPath,
    closed_geometry: Option<BezPath>,
    raster_path: tiny_skia::Path,
    rule: FillRule,
    cached: Option<(PathRasterSpec, VectorPaint, VectorFrame)>,
}
impl VectorPath {
    pub fn fill_rule(&self) -> FillRule {
        self.rule
    }
    pub fn new(elements: &[VectorElement], rule: FillRule) -> Result<Self, PathError> {
        let implicit_close = Self::validate(elements)?;
        // Construct only after validation: malformed element streams must not
        // reach BezPath's internal invariants.
        Self::prepare(BezPath::from_vec(elements.to_vec()), rule, implicit_close)
    }
    fn validate(elements: &[VectorElement]) -> Result<bool, PathError> {
        if elements.is_empty() || elements.len() > MAX_ELEMENTS {
            return Err(PathError::InvalidGeometry);
        }
        let mut open = false;
        let mut implicit_close = false;
        for &e in elements {
            match e {
                VectorElement::MoveTo(p) if valid(p) => {
                    implicit_close |= open;
                    open = true;
                }
                VectorElement::LineTo(p) if open && valid(p) => {}
                VectorElement::QuadTo(a, b) if open && valid(a) && valid(b) => {}
                VectorElement::CurveTo(a, b, c) if open && valid(a) && valid(b) && valid(c) => {}
                VectorElement::ClosePath if open => {
                    open = false;
                }
                _ => return Err(PathError::InvalidGeometry),
            }
        }
        Ok(implicit_close || open)
    }
    fn from_owned(source: BezPath, rule: FillRule) -> Result<Self, PathError> {
        let implicit_close = Self::validate(source.elements())?;
        Self::prepare(source, rule, implicit_close)
    }
    fn prepare(source: BezPath, rule: FillRule, implicit_close: bool) -> Result<Self, PathError> {
        let closed_geometry = if implicit_close {
            let mut geometry = BezPath::new();
            let mut open = false;
            for &e in source.elements() {
                match e {
                    VectorElement::MoveTo(p) => {
                        if open {
                            geometry.close_path();
                        }
                        geometry.move_to(p);
                        open = true;
                    }
                    VectorElement::LineTo(p) => geometry.line_to(p),
                    VectorElement::QuadTo(a, b) => geometry.quad_to(a, b),
                    VectorElement::CurveTo(a, b, c) => geometry.curve_to(a, b, c),
                    VectorElement::ClosePath => {
                        geometry.close_path();
                        open = false;
                    }
                }
            }
            if open {
                geometry.close_path();
            }
            Some(geometry)
        } else {
            None
        };
        let geometry = closed_geometry.as_ref().unwrap_or(&source);
        let mut builder = tiny_skia::PathBuilder::new();
        for &e in geometry.elements() {
            match e {
                VectorElement::MoveTo(p) => builder.move_to(p.x as f32, p.y as f32),
                VectorElement::LineTo(p) => builder.line_to(p.x as f32, p.y as f32),
                VectorElement::QuadTo(a, b) => {
                    builder.quad_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32)
                }
                VectorElement::CurveTo(a, b, c) => builder.cubic_to(
                    a.x as f32, a.y as f32, b.x as f32, b.y as f32, c.x as f32, c.y as f32,
                ),
                VectorElement::ClosePath => builder.close(),
            }
        }
        let raster_path = builder.finish().ok_or(PathError::InvalidGeometry)?;
        Ok(Self {
            source,
            closed_geometry,
            raster_path,
            rule,
            cached: None,
        })
    }
    pub fn from_svg_path(data: &str, rule: FillRule) -> Result<Self, PathError> {
        if data.len() > 1024 * 1024 {
            return Err(PathError::InvalidGeometry);
        }
        let path = BezPath::from_svg(data).map_err(|_| PathError::InvalidGeometry)?;
        Self::from_owned(path, rule)
    }
    fn fill_geometry(&self) -> &BezPath {
        self.closed_geometry.as_ref().unwrap_or(&self.source)
    }
    pub fn elements(&self) -> &[VectorElement] {
        self.source.elements()
    }
    /// Prepare a stroke as filled geometry. Original open subpaths are preserved.
    /// Drawing and pointer tests use the same outline, including caps, joins and gaps.
    pub fn stroke_outline(&self, style: &VectorStroke, tolerance: f64) -> Result<Self, PathError> {
        if !style.is_finite()
            || !(0.001..=10000.0).contains(&style.width)
            || !(1.0..=100.0).contains(&style.miter_limit)
            || !(0.01..=10.0).contains(&tolerance)
            || style.dash_pattern.len() > 64
            || style
                .dash_pattern
                .iter()
                .any(|d| *d < 0.01 || *d > MAX_COORD)
            || style.dash_offset.abs() > MAX_COORD
        {
            return Err(PathError::InvalidStroke);
        }
        // Bound work before expanding dashes. Control polygon length upper-bounds arc length.
        if !style.dash_pattern.is_empty() {
            let mut length = 0.0;
            let mut last = VectorPoint::ORIGIN;
            let mut first = last;
            for &el in self.source.elements() {
                match el {
                    VectorElement::MoveTo(p) => {
                        last = p;
                        first = p;
                    }
                    VectorElement::LineTo(p) => {
                        length += last.distance(p);
                        last = p;
                    }
                    VectorElement::QuadTo(a, b) => {
                        length += last.distance(a) + a.distance(b);
                        last = b;
                    }
                    VectorElement::CurveTo(a, b, c) => {
                        length += last.distance(a) + a.distance(b) + b.distance(c);
                        last = c;
                    }
                    VectorElement::ClosePath => {
                        length += last.distance(first);
                        last = first;
                    }
                }
            }
            let min_dash = style
                .dash_pattern
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
            if length / min_dash > MAX_ELEMENTS as f64 {
                return Err(PathError::InvalidStroke);
            }
        }
        let outline = kurbo::stroke(
            self.source.elements().iter().copied(),
            style,
            &kurbo::StrokeOpts::default(),
            tolerance,
        );
        Self::from_owned(outline, FillRule::NonZero)
    }
    /// True curve extrema, not the control point bounding box.
    pub fn bounds(&self, transform: VectorTransform) -> Option<ui_core::Rect> {
        if !valid_transform(transform) {
            return None;
        }
        // Transforming a borrowed path creates temporary geometry; do this on
        // geometry/transform changes, not in the per-pointer hit-test path.
        let r = (transform * self.fill_geometry()).bounding_box();
        if ![r.x0, r.y0, r.x1, r.y1]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= f32::MAX as f64)
        {
            return None;
        }
        Some(ui_core::Rect::from_min_max(
            Vec2::new(r.x0 as f32, r.y0 as f32),
            Vec2::new(r.x1 as f32, r.y1 as f32),
        ))
    }
    /// Inverse-transform the pointer; evaluate curve winding with the same fill
    /// rule as rasterization. No per-hit geometry cloning or flattening.
    pub fn hit_test(&self, point: Vec2, transform: VectorTransform) -> bool {
        if !valid_transform(transform) || !point.x.is_finite() || !point.y.is_finite() {
            return false;
        }
        let local = transform.inverse() * VectorPoint::new(point.x as f64, point.y as f64);
        if !valid(local) {
            return false;
        }
        let winding = self.fill_geometry().winding(local);
        match self.rule {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => winding % 2 != 0,
        }
    }
    pub fn raster(&mut self, spec: PathRasterSpec) -> Result<&VectorFrame, PathError> {
        self.raster_painted(spec, &VectorPaint::Solid(spec.color))
    }
    /// Rasterize a prepared solid or gradient fill. Reuses pixels if the paint and transform match.
    pub fn raster_painted(
        &mut self,
        spec: PathRasterSpec,
        paint: &VectorPaint,
    ) -> Result<&VectorFrame, PathError> {
        if !valid_raster_size(spec.width, spec.height) {
            return Err(PathError::InvalidSize);
        }
        if !valid_transform(spec.transform) {
            return Err(PathError::InvalidTransform);
        }
        if self
            .cached
            .as_ref()
            .is_some_and(|(s, p, _)| *s == spec && p == paint)
        {
            return self
                .cached
                .as_ref()
                .map(|(_, _, f)| f)
                .ok_or(PathError::Allocation);
        }
        let mut pix =
            tiny_skia::Pixmap::new(spec.width, spec.height).ok_or(PathError::Allocation)?;
        let paint_shader = paint.shader()?;
        let sk_paint = tiny_skia::Paint {
            shader: paint_shader,
            anti_alias: true,
            ..Default::default()
        };
        let [a, b, c, d, e, f] = spec.transform.as_coeffs();
        let t = tiny_skia::Transform::from_row(
            a as f32, b as f32, c as f32, d as f32, e as f32, f as f32,
        );
        let rule = match self.rule {
            FillRule::NonZero => tiny_skia::FillRule::Winding,
            FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
        };
        pix.fill_path(&self.raster_path, &sk_paint, rule, t, None);
        self.cached = Some((spec, paint.clone(), VectorFrame::from_pixmap(pix)));
        self.cached
            .as_ref()
            .map(|(_, _, f)| f)
            .ok_or(PathError::Allocation)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_paths_reuse_source_and_open_paths_preserve_stroke_geometry() {
        let closed = VectorPath::from_svg_path("M0 0 H20 V20 H0 Z", FillRule::NonZero).unwrap();
        assert!(closed.closed_geometry.is_none());
        let open = VectorPath::from_svg_path("M0 0 H20 V20 H0", FillRule::NonZero).unwrap();
        assert!(open.closed_geometry.is_some());
        assert_eq!(
            closed.bounds(VectorTransform::IDENTITY),
            open.bounds(VectorTransform::IDENTITY)
        );
        assert_eq!(
            closed.hit_test(Vec2::new(10., 10.), VectorTransform::IDENTITY),
            open.hit_test(Vec2::new(10., 10.), VectorTransform::IDENTITY)
        );
        assert!(!matches!(
            open.elements().last(),
            Some(VectorElement::ClosePath)
        ));
        assert!(VectorPath::new(
            &[VectorElement::LineTo(VectorPoint::new(2., 3.))],
            FillRule::NonZero
        )
        .is_err());
    }
    #[test]
    fn transformed_holes_and_pixels_agree() {
        let data = "M0 0 H30 V30 H0 Z M10 10 H20 V20 H10 Z";
        let mut p = VectorPath::from_svg_path(data, FillRule::EvenOdd).unwrap();
        let t = VectorTransform::translate((40.0, 5.0))
            * VectorTransform::rotate(std::f64::consts::FRAC_PI_2);
        assert!(p.hit_test(Vec2::new(35.0, 10.0), t));
        assert!(!p.hit_test(Vec2::new(25.0, 20.0), t));
        let bounds = p.bounds(t).unwrap();
        assert!((bounds.min.x - 10.0).abs() < 1e-4);
        assert!((bounds.max.y - 35.0).abs() < 1e-4);
        let spec = PathRasterSpec {
            width: 48,
            height: 48,
            transform: t,
            color: Color::rgb(32, 180, 120),
        };
        let a = p.raster(spec).unwrap().clone();
        assert_eq!(
            &a.rgba[(10 * 48 + 35) * 4..(10 * 48 + 35) * 4 + 4],
            &[32, 180, 120, 255]
        );
        assert_eq!(a.rgba[(20 * 48 + 25) * 4 + 3], 0);
        assert!(Arc::ptr_eq(&a.rgba, &p.raster(spec).unwrap().rgba));
        let nonzero = VectorPath::from_svg_path(data, FillRule::NonZero).unwrap();
        assert!(nonzero.hit_test(Vec2::new(25.0, 20.0), t));
    }
    #[test]
    fn cubic_bounds_and_implicit_close() {
        let p = VectorPath::from_svg_path("M0 0 C0 100 100 100 100 0", FillRule::NonZero).unwrap();
        assert!((p.bounds(VectorTransform::IDENTITY).unwrap().max.y - 75.0).abs() < 1e-4);
        assert!(p.hit_test(Vec2::new(50.0, 30.0), VectorTransform::IDENTITY));
        assert!(!p.hit_test(Vec2::new(50.0, 80.0), VectorTransform::IDENTITY));
        assert!(!p.hit_test(Vec2::new(50.0, 30.0), VectorTransform::scale(0.0)));
    }
    #[test]
    fn rejects_bad_geometry_and_sizes() {
        assert!(VectorPath::new(
            &[VectorElement::LineTo(VectorPoint::new(1.0, 1.0))],
            FillRule::NonZero
        )
        .is_err());
        assert!(VectorPath::new(
            &[VectorElement::MoveTo(VectorPoint::new(f64::NAN, 1.0))],
            FillRule::NonZero
        )
        .is_err());
        let mut p = VectorPath::from_svg_path("M0 0 L10 0 L10 10 Z", FillRule::NonZero).unwrap();
        assert!(matches!(
            p.raster(PathRasterSpec {
                width: 4096,
                height: 4096,
                transform: VectorTransform::IDENTITY,
                color: Color::WHITE
            }),
            Err(PathError::InvalidSize)
        ));
    }
}

#[cfg(test)]
mod paint_and_stroke_tests {
    use super::*;
    use crate::{GradientSpread, VectorStop};
    fn spec() -> PathRasterSpec {
        PathRasterSpec {
            width: 80,
            height: 60,
            transform: VectorTransform::IDENTITY,
            color: Color::WHITE,
        }
    }
    fn alpha(f: &VectorFrame, x: usize, y: usize) -> u8 {
        f.rgba[(y * f.width as usize + x) * 4 + 3]
    }
    #[test]
    fn open_stroke_caps_and_dash_hit_match_pixels() {
        let source = VectorPath::from_svg_path("M10 20 H70", FillRule::NonZero).unwrap();
        assert!(!matches!(
            source.elements().last(),
            Some(VectorElement::ClosePath)
        ));
        let style = VectorStroke::new(6.0)
            .with_caps(VectorCap::Butt)
            .with_dashes(0.0, [10.0, 10.0]);
        let mut outline = source.stroke_outline(&style, 0.05).unwrap();
        let f = outline.raster(spec()).unwrap().clone();
        for (x, hit) in [
            (15, true),
            (25, false),
            (35, true),
            (45, false),
            (55, true),
            (65, false),
        ] {
            assert_eq!(
                outline.hit_test(Vec2::new(x as f32 + 0.5, 20.5), VectorTransform::IDENTITY),
                hit
            );
            assert_eq!(alpha(&f, x, 20) > 127, hit);
        }
        let round = source
            .stroke_outline(&VectorStroke::new(8.0).with_caps(VectorCap::Round), 0.05)
            .unwrap();
        let butt = source
            .stroke_outline(&VectorStroke::new(8.0).with_caps(VectorCap::Butt), 0.05)
            .unwrap();
        assert!(round.hit_test(Vec2::new(7.0, 20.0), VectorTransform::IDENTITY));
        assert!(!butt.hit_test(Vec2::new(7.0, 20.0), VectorTransform::IDENTITY));
        let t =
            VectorTransform::translate((40., 0.)) * VectorTransform::scale_non_uniform(0.5, 2.0);
        assert!(round.hit_test(Vec2::new(45., 40.), t));
        assert!(source
            .stroke_outline(&VectorStroke::new(1.0).with_dashes(0.0, [0.0, 0.0]), 0.05)
            .is_err());
    }
    #[test]
    fn gradient_color_and_cache_and_invalid_paint() {
        let mut path = VectorPath::from_svg_path("M0 0 H80 V60 H0 Z", FillRule::NonZero).unwrap();
        let stops: Arc<[VectorStop]> = Arc::from([
            VectorStop {
                offset: 0.,
                color: Color::rgb(255, 0, 0),
            },
            VectorStop {
                offset: 1.,
                color: Color::rgb(0, 0, 255),
            },
        ]);
        let linear = VectorPaint::Linear {
            start: Vec2::ZERO,
            end: Vec2::new(80., 0.),
            stops: stops.clone(),
            spread: GradientSpread::Pad,
        };
        let a = path.raster_painted(spec(), &linear).unwrap().clone();
        assert!(a.rgba[4] > a.rgba[6]);
        assert!(a.rgba[78 * 4 + 2] > a.rgba[78 * 4]);
        assert!(Arc::ptr_eq(
            &a.rgba,
            &path.raster_painted(spec(), &linear).unwrap().rgba
        ));
        let radial = VectorPaint::Radial {
            center: Vec2::new(40., 30.),
            radius: 25.,
            stops,
            spread: GradientSpread::Pad,
        };
        let b = path.raster_painted(spec(), &radial).unwrap().clone();
        assert!(b.rgba[(30 * 80 + 40) * 4] > 230);
        assert!(b.rgba[2] > 230);
        assert!(!Arc::ptr_eq(&a.rgba, &b.rgba));
        let bad = VectorPaint::Radial {
            center: Vec2::ZERO,
            radius: 0.,
            stops: Arc::from([]),
            spread: GradientSpread::Pad,
        };
        assert!(matches!(
            path.raster_painted(spec(), &bad),
            Err(PathError::InvalidPaint)
        ));
    }
}
