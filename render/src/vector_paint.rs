//! Retained paint descriptions. Gradients share immutable stops, and shader
//! construction occurs only on a raster cache miss.
use crate::vector_path::PathError;
use resvg::tiny_skia as sk;
use std::sync::Arc;
use ui_core::{Color, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorStop {
    pub offset: f32,
    pub color: Color,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GradientSpread {
    #[default]
    Pad,
    Reflect,
    Repeat,
}
impl GradientSpread {
    fn native(self) -> sk::SpreadMode {
        match self {
            Self::Pad => sk::SpreadMode::Pad,
            Self::Reflect => sk::SpreadMode::Reflect,
            Self::Repeat => sk::SpreadMode::Repeat,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum VectorPaint {
    Solid(Color),
    Linear {
        start: Vec2,
        end: Vec2,
        stops: Arc<[VectorStop]>,
        spread: GradientSpread,
    },
    Radial {
        center: Vec2,
        radius: f32,
        stops: Arc<[VectorStop]>,
        spread: GradientSpread,
    },
}
fn point(p: Vec2) -> Result<sk::Point, PathError> {
    if p.x.is_finite() && p.y.is_finite() && p.x.abs() <= 1.0e7 && p.y.abs() <= 1.0e7 {
        Ok(sk::Point::from_xy(p.x, p.y))
    } else {
        Err(PathError::InvalidPaint)
    }
}
fn native_color(c: Color) -> sk::Color {
    sk::Color::from_rgba8(c.r, c.g, c.b, c.a)
}
fn stops(s: &[VectorStop]) -> Result<Vec<sk::GradientStop>, PathError> {
    if !(2..=64).contains(&s.len())
        || s.iter()
            .any(|s| !s.offset.is_finite() || !(0.0..=1.0).contains(&s.offset))
        || s.windows(2).any(|s| s[0].offset > s[1].offset)
    {
        return Err(PathError::InvalidPaint);
    }
    Ok(s.iter()
        .map(|s| sk::GradientStop::new(s.offset, native_color(s.color)))
        .collect())
}
impl VectorPaint {
    pub(crate) fn shader(&self) -> Result<sk::Shader<'static>, PathError> {
        match self {
            Self::Solid(c) => Ok(sk::Shader::SolidColor(native_color(*c))),
            Self::Linear {
                start,
                end,
                stops: s,
                spread,
            } => {
                if (*end - *start).length_sq() <= 1e-12 {
                    return Err(PathError::InvalidPaint);
                }
                sk::LinearGradient::new(
                    point(*start)?,
                    point(*end)?,
                    stops(s)?,
                    spread.native(),
                    sk::Transform::identity(),
                )
                .ok_or(PathError::InvalidPaint)
            }
            Self::Radial {
                center,
                radius,
                stops: s,
                spread,
            } => {
                if !radius.is_finite() || *radius <= 0.0 || *radius > 1.0e7 {
                    return Err(PathError::InvalidPaint);
                }
                let c = point(*center)?;
                sk::RadialGradient::new(
                    c,
                    0.0,
                    c,
                    *radius,
                    stops(s)?,
                    spread.native(),
                    sk::Transform::identity(),
                )
                .ok_or(PathError::InvalidPaint)
            }
        }
    }
}
