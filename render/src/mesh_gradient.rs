//! Small direct mesh gradients, using existing vertex attributes and shader.
//! The raster paint API remains the general 64-stop quality path.
use crate::{GradientSpread, PathError, VectorPaint, VectorStop};
use std::sync::Arc;
use ui_core::{Color, Vec2};

#[derive(Debug, Clone, PartialEq)]
pub struct MeshGradient(Arc<GradientData>);

#[derive(Debug, PartialEq)]
struct GradientData {
    origin: Vec2,
    projection: Vec2,
    radial: bool,
    spread: GradientSpread,
    stops: [VectorStop; 4],
}
impl MeshGradient {
    /// Supports two through four ordered stops. More stops can use VectorPaint
    /// with the cached raster path. Reject invalid rather than silently simplify.
    pub fn new(paint: &VectorPaint) -> Result<Self, PathError> {
        let (origin, axis, radial, spread, stops) = match paint {
            VectorPaint::Linear {
                start,
                end,
                spread,
                stops,
            } => (*start, *end - *start, false, *spread, stops.as_ref()),
            VectorPaint::Radial {
                center,
                radius,
                spread,
                stops,
            } => {
                if !radius.is_finite() || *radius <= 0.0 {
                    return Err(PathError::InvalidPaint);
                }
                (
                    *center,
                    Vec2::new(*radius, 0.),
                    true,
                    *spread,
                    stops.as_ref(),
                )
            }
            _ => return Err(PathError::InvalidPaint),
        };
        if !(2..=4).contains(&stops.len())
            || !origin.x.is_finite()
            || !origin.y.is_finite()
            || !axis.x.is_finite()
            || !axis.y.is_finite()
            || !axis.length_sq().is_finite()
            || axis.length_sq() <= 1e-12
            || stops
                .iter()
                .any(|s| !s.offset.is_finite() || !(0.0..=1.0).contains(&s.offset))
            || stops.windows(2).any(|s| s[0].offset > s[1].offset)
        {
            return Err(PathError::InvalidPaint);
        }
        let mut padded = [stops[stops.len() - 1]; 4];
        padded[..stops.len()].copy_from_slice(stops);
        let projection = if radial {
            Vec2::splat(1.0 / axis.x)
        } else {
            axis * (1.0 / axis.length_sq())
        };
        Ok(Self(Arc::new(GradientData {
            origin,
            projection,
            radial,
            spread,
            stops: padded,
        })))
    }
    pub(crate) fn coordinates(&self, p: Vec2) -> Vec2 {
        let q = p - self.0.origin;
        if self.0.radial {
            q * self.0.projection.x
        } else {
            Vec2::new(q.x * self.0.projection.x + q.y * self.0.projection.y, 0.)
        }
    }
    pub(crate) fn parameters(&self) -> ([f32; 4], [[f32; 4]; 4], f32, f32) {
        (
            self.0.stops.map(|s| s.offset),
            self.0.stops.map(|s| s.color.to_f32_rgba()),
            match self.0.spread {
                GradientSpread::Pad => 0.,
                GradientSpread::Repeat => 1.,
                GradientSpread::Reflect => 2.,
            },
            if self.0.radial { 1. } else { 0. },
        )
    }
    pub fn sample(&self, p: Vec2) -> Color {
        let q = self.coordinates(p);
        let t = if self.0.radial { q.length() } else { q.x };
        if !t.is_finite() {
            return Color::rgba(0, 0, 0, 0);
        }
        let t = match self.0.spread {
            GradientSpread::Pad => t.clamp(0., 1.),
            GradientSpread::Repeat => t.rem_euclid(1.),
            GradientSpread::Reflect => 1. - (t.rem_euclid(2.) - 1.).abs(),
        };
        if t < self.0.stops[0].offset {
            return self.0.stops[0].color;
        }
        for pair in self.0.stops.windows(2) {
            if t < pair[1].offset {
                return pair[0].color.lerp(
                    pair[1].color,
                    (t - pair[0].offset) / (pair[1].offset - pair[0].offset),
                );
            }
        }
        self.0.stops[3].color
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_stop_reflect_and_radial() {
        let stops = Arc::from([
            VectorStop {
                offset: 0.,
                color: Color::BLACK,
            },
            VectorStop {
                offset: 0.5,
                color: Color::rgb(255, 0, 0),
            },
            VectorStop {
                offset: 1.,
                color: Color::WHITE,
            },
        ]);
        let g = MeshGradient::new(&VectorPaint::Linear {
            start: Vec2::ZERO,
            end: Vec2::new(100., 0.),
            stops,
            spread: GradientSpread::Reflect,
        })
        .unwrap();
        assert_eq!(g.sample(Vec2::new(50., 2.)), Color::rgb(255, 0, 0));
        assert_eq!(g.sample(Vec2::new(150., 2.)), Color::rgb(255, 0, 0));
        assert_eq!(g.sample(Vec2::new(200., 0.)), Color::BLACK);
    }
}
