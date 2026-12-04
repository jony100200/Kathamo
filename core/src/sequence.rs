//! Explicit-time, allocation-free sampling of validated animation sequences.
//! Each sequence is a single property lane; apps compose independent lanes
//! against the same clock. No callbacks, domain actions, or background timers.
use crate::{Ease, FrameRate, MotionPose, Vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionClip {
    pub start: f64,
    pub duration: f64,
    pub from: f32,
    pub to: f32,
    pub ease: Ease,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SequenceError {
    Empty,
    InvalidClip,
    Overlap,
    InvalidRepeat,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playback {
    Once,
    /// Number of complete forward passes; None means unlimited.
    Repeat(Option<u32>),
    /// Number of forward-and-back cycles; None means unlimited.
    PingPong(Option<u32>),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SequenceSample {
    pub value: f32,
    pub active: bool,
}

fn interpolate(a: f32, b: f32, t: f64) -> f32 {
    ((a as f64) * (1.0 - t) + (b as f64) * t).clamp(-(f32::MAX as f64), f32::MAX as f64) as f32
}
#[derive(Debug, Clone, Copy)]
pub struct MotionSequence<'a> {
    clips: &'a [MotionClip],
    duration: f64,
    playback: Playback,
}
impl<'a> MotionSequence<'a> {
    /// Clips are sorted, non-overlapping, and may leave holds between clips.
    /// Validate once; subsequent samples binary search the borrowed lane.
    pub fn new(clips: &'a [MotionClip], playback: Playback) -> Result<Self, SequenceError> {
        if clips.is_empty() {
            return Err(SequenceError::Empty);
        }
        let mut end = 0.0;
        for (i, c) in clips.iter().enumerate() {
            if !c.start.is_finite()
                || c.start < 0.0
                || !c.duration.is_finite()
                || c.duration <= 0.0
                || !c.from.is_finite()
                || !c.to.is_finite()
                || !(c.start + c.duration).is_finite()
                || c.start + c.duration <= c.start
            {
                return Err(SequenceError::InvalidClip);
            }
            if i > 0 && c.start < end {
                return Err(SequenceError::Overlap);
            }
            end = c.start + c.duration;
        }
        let cycles = match playback {
            Playback::Once => Some(1),
            Playback::Repeat(n) | Playback::PingPong(n) => n,
        };
        if cycles == Some(0)
            || !(end * 2.0).is_finite()
            || cycles.is_some_and(|n| !(end * 2.0 * n as f64).is_finite())
        {
            return Err(SequenceError::InvalidRepeat);
        }
        Ok(Self {
            clips,
            duration: end,
            playback,
        })
    }
    pub fn duration(self) -> f64 {
        self.duration
    }
    fn lane(self, t: f64) -> f32 {
        let i = self.clips.partition_point(|c| c.start <= t);
        if i == 0 {
            return self.clips[0].from;
        }
        let c = self.clips[i - 1];
        if t >= c.start + c.duration {
            return c.to;
        }
        interpolate(c.from, c.to, c.ease.sample((t - c.start) / c.duration))
    }
    pub fn sample(self, seconds: f64, reduced: bool) -> Option<SequenceSample> {
        if !seconds.is_finite() {
            return None;
        }
        // Reduced motion presents the final meaningful forward state rather
        // than hiding content or continuing a decorative loop.
        if reduced {
            return Some(SequenceSample {
                value: self.lane(self.duration),
                active: false,
            });
        }
        let t = seconds.max(0.0);
        let (time, active) = match self.playback {
            Playback::Once => (t.min(self.duration), t < self.duration),
            Playback::Repeat(n) => {
                if n.is_some_and(|n| t >= self.duration * n as f64) {
                    (self.duration, false)
                } else {
                    (t.rem_euclid(self.duration), true)
                }
            }
            Playback::PingPong(n) => {
                let cycle = self.duration * 2.0;
                if n.is_some_and(|n| t >= cycle * n as f64) {
                    (0.0, false)
                } else {
                    let phase = t.rem_euclid(cycle);
                    (
                        if phase <= self.duration {
                            phase
                        } else {
                            cycle - phase
                        },
                        true,
                    )
                }
            }
        };
        Some(SequenceSample {
            value: self.lane(time),
            active,
        })
    }
    pub fn sample_frame(
        self,
        rate: FrameRate,
        frame: u64,
        reduced: bool,
    ) -> Option<SequenceSample> {
        self.sample(rate.seconds(frame), reduced)
    }
}

/// An interruptible scalar transition. Retargeting starts at the currently
/// displayed value, not the previous endpoint. No state map or allocation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    from: f32,
    target: f32,
    start: f64,
    duration: f64,
    ease: Ease,
}
impl Transition {
    pub fn new(value: f32) -> Self {
        let value = if value.is_finite() { value } else { 0.0 };
        Self {
            from: value,
            target: value,
            start: 0.0,
            duration: 0.0,
            ease: Ease::Linear,
        }
    }
    pub fn target(self) -> f32 {
        self.target
    }
    pub fn sample(self, now: f64, reduced: bool) -> SequenceSample {
        if reduced || self.duration <= 0.0 || self.from == self.target {
            return SequenceSample {
                value: self.target,
                active: false,
            };
        }
        let t = if now.is_finite() {
            ((now - self.start) / self.duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        SequenceSample {
            value: interpolate(self.from, self.target, self.ease.sample(t)),
            active: t < 1.0,
        }
    }
    /// Calling with an unchanged target does not restart a running transition.
    /// Reduced motion snaps permanently, preventing a later backwards jump.
    pub fn retarget(
        &mut self,
        target: f32,
        now: f64,
        duration: f64,
        ease: Ease,
        reduced: bool,
    ) -> bool {
        if !target.is_finite()
            || !now.is_finite()
            || !duration.is_finite()
            || duration < 0.0
            || !(now + duration).is_finite()
        {
            return false;
        }
        if reduced || duration == 0.0 {
            *self = Self::new(target);
            return true;
        }
        if target == self.target {
            return true;
        }
        let value = self.sample(now, false).value;
        *self = Self {
            from: value,
            target,
            start: now,
            duration,
            ease,
        };
        true
    }
    /// Use the existing native runner's idle-aware clock, not a second timer.
    /// Headless/instant mode settles; request redraw only while a transition runs.
    pub fn live(&mut self, target: f32, duration: f64, ease: Ease) -> f32 {
        let reduced = !crate::motion::ambient_running();
        let now = crate::motion::clock_seconds();
        self.retarget(target, now, duration, ease, reduced);
        let sample = self.sample(now, reduced);
        if sample.active {
            crate::motion::request_frame();
        }
        sample.value
    }
}

/// Independent transform channels for reusable components. Rotation is radians;
/// no angle wrapping is imposed, so intentional full turns remain possible.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformPose {
    pub translation: Vec2,
    pub scale: Vec2,
    pub rotation: f32,
    pub opacity: f32,
}
impl Default for TransformPose {
    fn default() -> Self {
        Self {
            translation: Vec2::ZERO,
            scale: Vec2::splat(1.0),
            rotation: 0.0,
            opacity: 1.0,
        }
    }
}
impl From<MotionPose> for TransformPose {
    fn from(p: MotionPose) -> Self {
        Self {
            translation: p.offset,
            scale: Vec2::splat(p.scale),
            rotation: 0.0,
            opacity: p.opacity,
        }
    }
}
/// Named, borrowed property lanes; missing lanes use the base pose.
#[derive(Debug, Clone, Copy, Default)]
pub struct TransformSequence<'a> {
    pub x: Option<MotionSequence<'a>>,
    pub y: Option<MotionSequence<'a>>,
    pub scale_x: Option<MotionSequence<'a>>,
    pub scale_y: Option<MotionSequence<'a>>,
    pub rotation: Option<MotionSequence<'a>>,
    pub opacity: Option<MotionSequence<'a>>,
}
impl TransformSequence<'_> {
    pub fn sample(
        self,
        now: f64,
        base: TransformPose,
        reduced: bool,
    ) -> Option<(TransformPose, bool)> {
        if !now.is_finite() {
            return None;
        }
        let mut active = false;
        let mut lane = |s: Option<MotionSequence<'_>>, v: f32| {
            if let Some(sample) = s.and_then(|s| s.sample(now, reduced)) {
                active |= sample.active;
                sample.value
            } else {
                v
            }
        };
        let pose = TransformPose {
            translation: Vec2::new(
                lane(self.x, base.translation.x),
                lane(self.y, base.translation.y),
            ),
            scale: Vec2::new(
                lane(self.scale_x, base.scale.x),
                lane(self.scale_y, base.scale.y),
            ),
            rotation: lane(self.rotation, base.rotation),
            opacity: lane(self.opacity, base.opacity).clamp(0.0, 1.0),
        };
        Some((pose, active))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clip(start: f64, duration: f64, from: f32, to: f32) -> MotionClip {
        MotionClip {
            start,
            duration,
            from,
            to,
            ease: Ease::Linear,
        }
    }
    #[test]
    fn seek_gap_and_repeat_boundaries() {
        let clips = [clip(0., 1., 0., 10.), clip(2., 1., 10., 20.)];
        let s = MotionSequence::new(&clips, Playback::Repeat(Some(2))).unwrap();
        assert_eq!(s.sample(1.5, false).unwrap().value, 10.);
        assert_eq!(s.sample(3., false).unwrap().value, 0.);
        assert_eq!(
            s.sample(6., false),
            Some(SequenceSample {
                value: 20.,
                active: false
            })
        );
        assert_eq!(s.sample(0.5, false).unwrap().value, 5.);
        let p = MotionSequence::new(&clips, Playback::PingPong(Some(1))).unwrap();
        assert_eq!(p.sample(3., false).unwrap().value, 20.);
        assert_eq!(p.sample(3.5, false).unwrap().value, 15.);
        assert_eq!(
            p.sample(6., false),
            Some(SequenceSample {
                value: 0.,
                active: false
            })
        );
        assert_eq!(
            p.sample(1., true),
            Some(SequenceSample {
                value: 20.,
                active: false
            })
        );
        assert!(MotionSequence::new(&[clips[0], clip(0.5, 1., 0., 1.)], Playback::Once).is_err());
        assert!(MotionSequence::new(&clips, Playback::Repeat(Some(0))).is_err());
    }
    #[test]
    fn interruption_preserves_displayed_value() {
        let mut t = Transition::new(0.);
        assert!(t.retarget(10., 2., 1., Ease::Linear, false));
        assert_eq!(t.sample(2.4, false).value, 4.);
        assert!(t.retarget(0., 2.4, 1., Ease::Linear, false));
        assert_eq!(t.sample(2.4, false).value, 4.);
        assert!(t.retarget(0., 2.9, 1., Ease::Linear, false));
        assert_eq!(t.sample(2.9, false).value, 2.);
        assert!(!t.sample(3.4, false).active);
        assert!(t.retarget(5., 3.5, 1., Ease::Linear, true));
        assert_eq!(t.sample(3.5, false).value, 5.);
        assert!(!t.retarget(f32::NAN, 0., 1., Ease::Linear, false));
    }
    #[test]
    fn native_transition_wakes_only_while_active() {
        use crate::motion;
        motion::set_instant(false);
        motion::set_reduced_motion(false);
        motion::begin_frame(0.);
        let mut t = Transition::new(0.);
        assert_eq!(t.live(1., 0.1, Ease::Linear), 0.);
        assert!(motion::is_animating());
        for _ in 0..4 {
            motion::begin_frame(0.05);
            t.live(1., 0.1, Ease::Linear);
        }
        assert!(!motion::is_animating());
        motion::set_reduced_motion(true);
        motion::begin_frame(0.);
        assert_eq!(t.live(0., 0.1, Ease::Linear), 0.);
        assert!(!motion::is_animating());
        motion::set_reduced_motion(false);
        motion::set_instant(true);
    }
    #[test]
    fn multiple_lanes_share_frame_time() {
        let clips = [clip(0., 1., 0., 100.)];
        let s = MotionSequence::new(&clips, Playback::Once).unwrap();
        let frame = s
            .sample_frame(FrameRate::new(60, 1).unwrap(), 30, false)
            .unwrap();
        let seq = TransformSequence {
            x: Some(s),
            opacity: Some(s),
            ..Default::default()
        };
        let (p, active) = seq.sample(0.5, TransformPose::default(), false).unwrap();
        assert_eq!(frame.value, p.translation.x);
        assert_eq!(p.opacity, 1.);
        assert!(active);
    }
}
