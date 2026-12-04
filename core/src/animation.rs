//! Time-addressable motion primitives for UI and offline presentation.
//! No global clock, no worker, and no allocation while sampling a validated track.
use crate::{Rect, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ease {
    #[default]
    Linear,
    Hold,
    InOut,
    OutCubic,
    OutBack,
}
impl Ease {
    pub fn sample(self, progress: f64) -> f64 {
        let t = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if t == 0.0 || t == 1.0 {
            return t;
        }
        match self {
            Self::Linear => t,
            Self::Hold => 0.0,
            Self::InOut => t * t * (3.0 - 2.0 * t),
            Self::OutCubic => 1.0 - (1.0 - t).powi(3),
            Self::OutBack => {
                let u = t - 1.0;
                1.0 + 2.70158 * u * u * u + 1.70158 * u * u
            }
        }
    }
}

/// Easing applies from this key toward the next key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionKey {
    pub seconds: f64,
    pub value: f32,
    pub ease: Ease,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackError {
    Empty,
    NonFinite,
    Unordered,
}
#[derive(Debug, Clone, Copy)]
pub struct MotionTrack<'a> {
    keys: &'a [MotionKey],
}
impl<'a> MotionTrack<'a> {
    pub fn new(keys: &'a [MotionKey]) -> Result<Self, TrackError> {
        if keys.is_empty() {
            return Err(TrackError::Empty);
        }
        if keys
            .iter()
            .any(|k| !k.seconds.is_finite() || !k.value.is_finite())
        {
            return Err(TrackError::NonFinite);
        }
        if keys
            .windows(2)
            .any(|w| w[0].seconds >= w[1].seconds || !(w[1].seconds - w[0].seconds).is_finite())
        {
            return Err(TrackError::Unordered);
        }
        Ok(Self { keys })
    }
    pub fn sample(self, time: f64) -> Option<f32> {
        if !time.is_finite() {
            return None;
        }
        let i = self.keys.partition_point(|k| k.seconds <= time);
        if i == 0 {
            return Some(self.keys[0].value);
        }
        if i == self.keys.len() {
            return Some(self.keys[i - 1].value);
        }
        let a = self.keys[i - 1];
        let b = self.keys[i];
        let t = a.ease.sample((time - a.seconds) / (b.seconds - a.seconds));
        Some(
            ((a.value as f64) * (1.0 - t) + (b.value as f64) * t)
                .clamp(-(f32::MAX as f64), f32::MAX as f64) as f32,
        )
    }
}

/// Rational frame rate: seek by integer frame index rather than accumulating time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRate {
    numerator: u32,
    denominator: u32,
}
impl FrameRate {
    pub const fn new(numerator: u32, denominator: u32) -> Option<Self> {
        if numerator == 0 || denominator == 0 {
            None
        } else {
            Some(Self {
                numerator,
                denominator,
            })
        }
    }
    pub fn seconds(self, frame: u64) -> f64 {
        frame as f64 * self.denominator as f64 / self.numerator as f64
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionPose {
    pub offset: Vec2,
    pub scale: f32,
    pub opacity: f32,
}
impl MotionPose {
    pub const IDENTITY: Self = Self {
        offset: Vec2::ZERO,
        scale: 1.0,
        opacity: 1.0,
    };
    /// Same geometry for rendering and hit-testing.
    pub fn rect(self, rect: Rect) -> Rect {
        let size = rect.size() * self.scale.max(0.0);
        let center = rect.min + rect.size() * 0.5 + self.offset;
        Rect::from_min_size(center - size * 0.5, size)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotionPreset {
    Slide { offset: Vec2 },
    Pop,
    Fade,
}
impl MotionPreset {
    /// Sample a transition, or return the settled pose for reduced-motion mode.
    pub fn sample(self, seconds: f64, duration: f64, reduced_motion: bool) -> MotionPose {
        if reduced_motion || !duration.is_finite() || duration <= 0.0 {
            return MotionPose::IDENTITY;
        }
        let t = if seconds.is_finite() {
            (seconds / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let opacity = Ease::OutCubic.sample(t) as f32;
        match self {
            Self::Slide { offset } => MotionPose {
                offset: offset.safe() * (1.0 - opacity),
                scale: 1.0,
                opacity,
            },
            Self::Pop => MotionPose {
                offset: Vec2::ZERO,
                scale: 0.85 + 0.15 * Ease::OutBack.sample(t) as f32,
                opacity,
            },
            Self::Fade => MotionPose {
                opacity,
                ..MotionPose::IDENTITY
            },
        }
    }
}

/// Stagger an item without maintaining a timer per object.
pub fn stagger_time(seconds: f64, index: usize, interval: f64) -> f64 {
    seconds - index as f64 * interval.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seek_and_hold() {
        let keys = [
            MotionKey {
                seconds: 0.0,
                value: 2.0,
                ease: Ease::Hold,
            },
            MotionKey {
                seconds: 1.0,
                value: 4.0,
                ease: Ease::Linear,
            },
            MotionKey {
                seconds: 2.0,
                value: 8.0,
                ease: Ease::Linear,
            },
        ];
        let t = MotionTrack::new(&keys).unwrap();
        assert_eq!(t.sample(1.5), Some(6.0));
        assert_eq!(t.sample(0.9), Some(2.0));
        assert_eq!(t.sample(1.0), Some(4.0));
        assert_eq!(t.sample(1.5), Some(6.0));
        assert_eq!(t.sample(f64::NAN), None);
        assert!(matches!(
            MotionTrack::new(&[keys[1], keys[0]]),
            Err(TrackError::Unordered)
        ));
    }
    #[test]
    fn exact_frame_clock_and_presets() {
        let fps = FrameRate::new(30000, 1001).unwrap();
        assert_eq!(fps.seconds(30000), 1001.0);
        assert_eq!(
            MotionPreset::Pop.sample(1.0, 1.0, false),
            MotionPose::IDENTITY
        );
        assert_eq!(
            MotionPreset::Pop.sample(0.0, 1.0, true),
            MotionPose::IDENTITY
        );
        assert!(
            MotionPreset::Slide {
                offset: Vec2::new(20.0, 0.0)
            }
            .sample(0.5, 1.0, false)
            .offset
            .x < 20.0
        );
        assert_eq!(stagger_time(1.0, 2, 0.25), 0.5);
    }
}
