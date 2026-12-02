//! Renderer-owned GPU allocation accounting. Estimates exclude driver overhead,
//! swapchain images, staging allocations, and application-owned external textures.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuResourceBudget {
    /// Persistent RGBA8 images uploaded by the application. None preserves legacy behavior.
    pub max_owned_image_bytes: Option<u64>,
    /// Sum of allocated vertex and index buffers.
    pub max_geometry_bytes: Option<u64>,
    /// Limit for the optional backdrop texture chain; zero disables blur.
    pub max_backdrop_bytes: Option<u64>,
}

impl Default for GpuResourceBudget {
    fn default() -> Self {
        Self {
            max_owned_image_bytes: None,
            max_geometry_bytes: None,
            max_backdrop_bytes: None,
        }
    }
}

impl GpuResourceBudget {
    /// Opt-in policy for a UI sharing hardware with inference or creative compute.
    pub const fn ai_shared() -> Self {
        Self {
            max_owned_image_bytes: Some(128 * 1024 * 1024),
            max_geometry_bytes: Some(32 * 1024 * 1024),
            max_backdrop_bytes: Some(0),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GpuResourceStats {
    pub owned_image_bytes: u64,
    pub owned_images: usize,
    pub external_views: usize,
    pub cached_image_bytes: u64,
    pub cached_images: usize,
    pub cache_evictions: u64,
    pub vertex_buffer_bytes: u64,
    pub index_buffer_bytes: u64,
    pub atlas_bytes: u64,
    pub backdrop_bytes: u64,
    pub offscreen_bytes: u64,
}

impl GpuResourceStats {
    pub fn estimated_owned_bytes(self) -> u64 {
        self.owned_image_bytes
            .saturating_add(self.vertex_buffer_bytes)
            .saturating_add(self.index_buffer_bytes)
            .saturating_add(self.atlas_bytes)
            .saturating_add(self.backdrop_bytes)
            .saturating_add(self.offscreen_bytes)
    }
}

pub(crate) fn image_bytes(width: u32, height: u32) -> Option<u64> {
    u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(4)
}

pub(crate) fn image_admission(
    used: u64,
    replaced: u64,
    requested: u64,
    limit: Option<u64>,
) -> Result<u64, String> {
    let projected = used
        .checked_sub(replaced)
        .and_then(|n| n.checked_add(requested))
        .ok_or_else(|| "GPU image byte accounting overflow".to_string())?;
    if limit.is_some_and(|limit| projected > limit) {
        return Err(format!(
            "GPU image budget exceeded: {projected} bytes requested in total"
        ));
    }
    Ok(projected)
}

/// Grow geometrically where possible, but never round beyond the device or user limit.
pub(crate) fn geometry_capacity(
    current: (u64, u64),
    required: (u64, u64),
    device_limit: u64,
    budget: Option<u64>,
) -> Result<(u64, u64), String> {
    let minimum = (current.0.max(required.0), current.1.max(required.1));
    let fits = |pair: (u64, u64)| {
        pair.0 <= device_limit
            && pair.1 <= device_limit
            && pair
                .0
                .checked_add(pair.1)
                .is_some_and(|sum| budget.is_none_or(|max| sum <= max))
    };
    if !fits(minimum) {
        return Err("GPU geometry buffer budget or device limit exceeded".into());
    }
    let grow = |old: u64, needed: u64| {
        if needed <= old {
            old
        } else {
            needed
                .checked_next_power_of_two()
                .unwrap_or(needed)
                .min(device_limit)
        }
    };
    let preferred = (grow(current.0, required.0), grow(current.1, required.1));
    Ok(if fits(preferred) { preferred } else { minimum })
}

/// Eviction is explicit opt-in. Existing image uploads and external views are pinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImageResidency {
    Thumbnail,
    Preview,
    Pinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderingProfile {
    Eco,
    Balanced,
    Performance,
    AiShared,
}

impl RenderingProfile {
    pub const fn budget(self) -> GpuResourceBudget {
        const MIB: u64 = 1024 * 1024;
        match self {
            Self::Eco => GpuResourceBudget {
                max_owned_image_bytes: Some(64 * MIB),
                max_geometry_bytes: Some(16 * MIB),
                max_backdrop_bytes: Some(0),
            },
            Self::Balanced => GpuResourceBudget {
                max_owned_image_bytes: Some(256 * MIB),
                max_geometry_bytes: Some(64 * MIB),
                max_backdrop_bytes: Some(32 * MIB),
            },
            Self::Performance => GpuResourceBudget {
                max_owned_image_bytes: None,
                max_geometry_bytes: None,
                max_backdrop_bytes: None,
            },
            Self::AiShared => GpuResourceBudget::ai_shared(),
        }
    }
}

/// Input from the application's authoritative hardware monitor, not a second
/// hardware discovery service inside the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourcePressure {
    Normal,
    Constrained,
    Critical,
    ComputeReserved,
}

/// An application-owned monitor sample. Sequence must increase for each
/// new observation within a monitor session; use a new policy on reconnect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceSample {
    pub sequence: u64,
    pub pressure: ResourcePressure,
}

/// Downgrade immediately; restore the preferred profile after three normal samples.
/// A sample is a monitor update (not a frame). Failed transitions can be retried.
#[derive(Debug, Clone, Copy)]
pub struct AdaptiveProfile {
    preferred: RenderingProfile,
    active: RenderingProfile,
    normal_samples: u8,
    latest_sequence: Option<u64>,
    pending: RenderingProfile,
}

impl AdaptiveProfile {
    pub fn new(preferred: RenderingProfile) -> Self {
        Self {
            preferred,
            active: preferred,
            normal_samples: 0,
            latest_sequence: None,
            pending: preferred,
        }
    }
    pub fn active(&self) -> RenderingProfile {
        self.active
    }
    /// An unsequenced observation updates the same pending transition as a
    /// sequenced observation. Do not count the same monitor event through both APIs.
    pub fn observe(&mut self, pressure: ResourcePressure) -> RenderingProfile {
        self.pending = match pressure {
            ResourcePressure::Normal => {
                self.normal_samples = self.normal_samples.saturating_add(1);
                if self.normal_samples >= 3 {
                    self.preferred
                } else {
                    self.active
                }
            }
            other => {
                self.normal_samples = 0;
                match other {
                    ResourcePressure::Critical => RenderingProfile::Eco,
                    ResourcePressure::Constrained | ResourcePressure::ComputeReserved => {
                        if self.preferred == RenderingProfile::Eco
                            || self.active == RenderingProfile::Eco
                        {
                            RenderingProfile::Eco
                        } else {
                            RenderingProfile::AiShared
                        }
                    }
                    ResourcePressure::Normal => unreachable!(),
                }
            }
        };
        self.pending
    }
    /// Ignore repeated and out-of-order monitor samples. An unsuccessful
    /// transition can still be retried without counting another observation.
    pub fn observe_sample(&mut self, sample: ResourceSample) -> RenderingProfile {
        if self
            .latest_sequence
            .is_none_or(|sequence| sample.sequence > sequence)
        {
            self.latest_sequence = Some(sample.sequence);
            self.observe(sample.pressure);
        }
        self.pending
    }
    pub(crate) fn applied(&mut self, profile: RenderingProfile) {
        self.active = profile;
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EvictionCandidate {
    pub id: u64,
    pub bytes: u64,
    pub residency: ImageResidency,
    pub last_used: u64,
}

/// Plan first: if no valid set fits, do not discard any textures.
pub(crate) fn eviction_plan(
    used: u64,
    replaced: u64,
    requested: u64,
    limit: Option<u64>,
    incoming: ImageResidency,
    candidates: impl Iterator<Item = EvictionCandidate>,
) -> Result<Vec<u64>, String> {
    let projected = image_admission(used, replaced, requested, None)?;
    let Some(limit) = limit else {
        return Ok(Vec::new());
    };
    if projected <= limit {
        return Ok(Vec::new());
    }
    let mut candidates: Vec<_> = candidates
        .filter(|c| c.residency != ImageResidency::Pinned && c.residency <= incoming)
        .collect();
    candidates.sort_unstable_by_key(|c| (c.residency, c.last_used, c.id));
    let mut remaining = projected;
    let mut victims = Vec::new();
    for candidate in candidates {
        remaining = remaining
            .checked_sub(candidate.bytes)
            .ok_or("GPU image eviction accounting underflow")?;
        victims.push(candidate.id);
        if remaining <= limit {
            return Ok(victims);
        }
    }
    Err(format!(
        "GPU image budget cannot be met without removing protected resources: {projected} bytes"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_is_priority_then_age_and_never_pinned() {
        let c = |id, bytes, residency, last_used| EvictionCandidate {
            id,
            bytes,
            residency,
            last_used,
        };
        let candidates = [
            c(1, 20, ImageResidency::Pinned, 0),
            c(2, 20, ImageResidency::Preview, 0),
            c(3, 20, ImageResidency::Thumbnail, 5),
            c(4, 20, ImageResidency::Thumbnail, 1),
        ];
        assert_eq!(
            eviction_plan(
                80,
                0,
                20,
                Some(60),
                ImageResidency::Pinned,
                candidates.into_iter()
            )
            .unwrap(),
            vec![4, 3]
        );
        assert!(eviction_plan(
            80,
            0,
            20,
            Some(40),
            ImageResidency::Thumbnail,
            candidates.into_iter()
        )
        .is_err());
        assert!(eviction_plan(
            80,
            0,
            0,
            Some(10),
            ImageResidency::Pinned,
            candidates.into_iter()
        )
        .is_err());
    }

    #[test]
    fn pressure_recovers_only_after_three_normal_samples() {
        let mut policy = AdaptiveProfile::new(RenderingProfile::Balanced);
        let p = policy.observe(ResourcePressure::ComputeReserved);
        assert_eq!(p, RenderingProfile::AiShared);
        policy.applied(p);
        assert_eq!(policy.observe(ResourcePressure::Normal), p);
        assert_eq!(policy.observe(ResourcePressure::Normal), p);
        assert_eq!(
            policy.observe(ResourcePressure::Normal),
            RenderingProfile::Balanced
        );
        let p = policy.observe(ResourcePressure::Critical);
        assert_eq!(p, RenderingProfile::Eco);
        policy.applied(p);
        assert_eq!(
            policy.observe(ResourcePressure::Constrained),
            RenderingProfile::Eco
        );
    }

    #[test]
    fn repeated_monitor_samples_do_not_restore_early() {
        let mut policy = AdaptiveProfile::new(RenderingProfile::Balanced);
        let sample = |sequence, pressure| ResourceSample { sequence, pressure };
        let p = policy.observe_sample(sample(10, ResourcePressure::ComputeReserved));
        assert_eq!(p, RenderingProfile::AiShared);
        policy.applied(p);
        for _ in 0..100 {
            assert_eq!(
                policy.observe_sample(sample(11, ResourcePressure::Normal)),
                p
            );
        }
        assert_eq!(
            policy.observe_sample(sample(9, ResourcePressure::Critical)),
            p
        );
        assert_eq!(
            policy.observe_sample(sample(12, ResourcePressure::Normal)),
            p
        );
        assert_eq!(
            policy.observe_sample(sample(13, ResourcePressure::Normal)),
            RenderingProfile::Balanced
        );
        // Same sample retries a failed admission without counting it twice.
        assert_eq!(
            policy.observe_sample(sample(13, ResourcePressure::Normal)),
            RenderingProfile::Balanced
        );
    }

    #[test]
    fn unsequenced_observation_does_not_leave_stale_pending_profile() {
        let mut policy = AdaptiveProfile::new(RenderingProfile::Balanced);
        let sample = ResourceSample {
            sequence: 10,
            pressure: ResourcePressure::ComputeReserved,
        };
        let next = policy.observe_sample(sample);
        policy.applied(next);
        assert_eq!(next, RenderingProfile::AiShared);
        let next = policy.observe(ResourcePressure::Critical);
        policy.applied(next);
        assert_eq!(next, RenderingProfile::Eco);
        assert_eq!(policy.observe_sample(sample), RenderingProfile::Eco);
    }

    #[test]
    fn image_replacement_admission_is_atomic_and_overflow_safe() {
        assert_eq!(image_bytes(4096, 4096), Some(64 * 1024 * 1024));
        assert_eq!(image_bytes(u32::MAX, u32::MAX), None);
        assert_eq!(image_admission(64, 32, 48, Some(80)).unwrap(), 80);
        assert!(image_admission(64, 32, 49, Some(80)).is_err());
        assert!(image_admission(u64::MAX, 0, 1, None).is_err());
    }

    #[test]
    fn geometry_growth_respects_device_and_combined_budget() {
        assert_eq!(
            geometry_capacity((64, 32), (100, 48), 256, None).unwrap(),
            (128, 64)
        );
        assert_eq!(
            geometry_capacity((64, 32), (100, 48), 256, Some(150)).unwrap(),
            (100, 48)
        );
        assert!(geometry_capacity((64, 32), (100, 48), 256, Some(147)).is_err());
        assert!(geometry_capacity((64, 32), (300, 48), 256, None).is_err());
        assert_eq!(
            geometry_capacity((64, 32), (100, 48), 110, None).unwrap(),
            (110, 64)
        );
    }
}
