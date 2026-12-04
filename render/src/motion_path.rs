//! Prepared arc-length tables for moving UI objects along an existing vector path.
//! Flatten once when edited; binary search the distance table when animated.
use crate::{PathError, VectorElement, VectorPath, VectorPoint, VectorTransform};
use ui_core::{TransformPose, Vec2};

const MAX_SAMPLES: usize = 65_536;
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPose {
    pub position: Vec2,
    pub rotation: f32,
}
#[derive(Debug, Clone, Copy)]
struct Sample {
    point: VectorPoint,
    distance: f64,
}
#[derive(Debug, Clone)]
pub struct MotionPath {
    samples: Vec<Sample>,
}
impl MotionPath {
    /// A single connected contour, including an optional explicit closing edge.
    /// Tolerance is in path-local coordinates. Disconnected subpaths are rejected.
    pub fn prepare(path: &VectorPath, tolerance: f64) -> Result<Self, PathError> {
        if !(0.01..=10.0).contains(&tolerance) || path.elements().len() > 4096 {
            return Err(PathError::InvalidGeometry);
        }
        let mut moves = 0;
        let mut last = VectorPoint::ORIGIN;
        let mut first = last;
        let mut complexity = 0.0;
        for &el in path.elements() {
            match el {
                VectorElement::MoveTo(p) => {
                    moves += 1;
                    last = p;
                    first = p;
                }
                VectorElement::LineTo(p) => {
                    last = p;
                }
                VectorElement::QuadTo(a, p) => {
                    complexity += last.distance(a) + a.distance(p);
                    last = p;
                }
                VectorElement::CurveTo(a, b, p) => {
                    complexity += last.distance(a) + a.distance(b) + b.distance(p);
                    last = p;
                }
                VectorElement::ClosePath => {
                    last = first;
                }
            }
        }
        // Conservative curve work bound before invoking the flattener.
        if moves != 1 || complexity / tolerance > 1_000_000.0 {
            return Err(PathError::InvalidGeometry);
        }
        let mut samples: Vec<Sample> = Vec::with_capacity(path.elements().len().min(MAX_SAMPLES));
        let mut overflow = false;
        let mut start = VectorPoint::ORIGIN;
        let mut push = |point: VectorPoint| {
            if overflow {
                return;
            }
            let distance = if let Some(last) = samples.last() {
                let delta = last.point.distance(point);
                if delta <= 0.0 {
                    return;
                }
                last.distance + delta
            } else {
                0.0
            };
            if samples.len() == MAX_SAMPLES || !distance.is_finite() {
                overflow = true;
                return;
            }
            samples.push(Sample { point, distance });
        };
        kurbo::flatten(path.elements().iter().copied(), tolerance, |el| match el {
            VectorElement::MoveTo(p) => {
                start = p;
                push(p);
            }
            VectorElement::LineTo(p) => push(p),
            VectorElement::ClosePath => push(start),
            _ => {}
        });
        if overflow || samples.len() < 2 {
            return Err(PathError::InvalidGeometry);
        }
        Ok(Self { samples })
    }
    pub fn length(&self) -> f64 {
        self.samples.last().map_or(0.0, |s| s.distance)
    }
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }
    /// Approximately constant speed; tangent is the local polyline direction.
    /// No allocation, geometry cloning or curve flattening during sampling.
    pub fn sample(&self, progress: f64) -> Option<PathPose> {
        if !progress.is_finite() {
            return None;
        }
        let distance = progress.clamp(0.0, 1.0) * self.length();
        let i = self
            .samples
            .partition_point(|p| p.distance <= distance)
            .clamp(1, self.samples.len() - 1);
        let a = self.samples[i - 1];
        let b = self.samples[i];
        let t = ((distance - a.distance) / (b.distance - a.distance)).clamp(0.0, 1.0);
        let delta = b.point - a.point;
        let p = a.point + delta * t;
        Some(PathPose {
            position: Vec2::new(p.x as f32, p.y as f32),
            rotation: delta.y.atan2(delta.x) as f32,
        })
    }
}
/// Compose a sampled pose about a local pivot. Translation is in parent
/// coordinates. Opacity is deliberately separate from geometric transforms.
pub fn pose_transform(pose: TransformPose, pivot: Vec2) -> VectorTransform {
    VectorTransform::translate((
        pose.translation.x as f64 + pivot.x as f64,
        pose.translation.y as f64 + pivot.y as f64,
    )) * VectorTransform::rotate(pose.rotation as f64)
        * VectorTransform::scale_non_uniform(pose.scale.x as f64, pose.scale.y as f64)
        * VectorTransform::translate((-pivot.x as f64, -pivot.y as f64))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::FillRule;
    #[test]
    fn length_and_tangent_on_unequal_segments() {
        let source = VectorPath::from_svg_path("M0 0 H90 V10", FillRule::NonZero).unwrap();
        let path = MotionPath::prepare(&source, 0.1).unwrap();
        assert_eq!(path.length(), 100.0);
        assert_eq!(path.sample(0.5).unwrap().position, Vec2::new(50., 0.));
        let s = path.sample(0.95).unwrap();
        assert_eq!(s.position, Vec2::new(90., 5.));
        assert!((s.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(path.sample(1.).unwrap().position, Vec2::new(90., 10.));
        assert!(path.sample(f64::NAN).is_none());
    }
    #[test]
    fn curved_paths_and_closure() {
        let source =
            VectorPath::from_svg_path("M0 0 C0 100 100 100 100 0", FillRule::NonZero).unwrap();
        let path = MotionPath::prepare(&source, 0.05).unwrap();
        assert!((path.length() - 200.).abs() < 0.5);
        let p = path.sample(0.5).unwrap().position;
        assert!((p.x - 50.).abs() < 0.2 && (p.y - 75.).abs() < 0.2);
        let closed = VectorPath::from_svg_path("M0 0 H10 V10 Z", FillRule::NonZero).unwrap();
        assert_eq!(
            MotionPath::prepare(&closed, 0.1)
                .unwrap()
                .sample(1.)
                .unwrap()
                .position,
            Vec2::ZERO
        );
        let multiple = VectorPath::from_svg_path("M0 0 H10 M20 20 H30", FillRule::NonZero).unwrap();
        assert!(MotionPath::prepare(&multiple, 0.1).is_err());
    }
    #[test]
    fn pivot_and_translation() {
        let pose = TransformPose {
            translation: Vec2::new(10., 20.),
            rotation: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        let pivot = Vec2::new(5., 5.);
        let t = pose_transform(pose, pivot);
        let p = t * VectorPoint::new(5., 5.);
        assert!((p.x - 15.).abs() < 1e-6 && (p.y - 25.).abs() < 1e-6);
    }
}
