//! Hardware GPU rendering backend built on `wgpu` (DX12 / Vulkan / Metal / GL).
//!
//! This is a real renderer, not a command counter:
//! * owns a `wgpu::Instance`, `Adapter`, `Device` and `Queue`;
//! * renders either into a window **surface/swapchain** (interactive) or into an
//!   **offscreen texture** (headless benchmarks, CI, screenshot comparison);
//! * tessellates every `DrawCommand` into vertices on the CPU, uploads them, and
//!   draws them with one pipeline (`shader.wgsl`) in scissor-clipped batches;
//! * rasterizes shaped glyphs and SVG icons once into an R8 atlas texture;
//! * detects genuine device loss (driver reset, `Device::destroy`, validation
//!   failure) and recreates adapter, device, pipeline and surface in `recover()`.

use crate::atlas_pack::{AtlasKey, ShelfPacker, Slot, ATLAS_SIZE};
use crate::backdrop::BackdropBlur;
use crate::backend::{BackendKind, RenderBackend, RenderStats};
use crate::command::{CommandBuffer, DrawCommand};
use crate::resources::{
    self, AdaptiveProfile, EvictionCandidate, GpuResourceBudget, GpuResourceStats, ImageResidency,
    RenderingProfile, ResourcePressure,
};
use crate::shapes::cubic_points;
use crate::text::{self, Face, GlyphKey, Mask};
use crate::vector::{IconKey, IconRasterCache};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use ui_core::{Color, CornerRadius, Rect, Stroke, Vec2};

/// Any OS window usable as a render target (e.g. `Arc<winit::window::Window>`).
pub type SharedWindow = Arc<dyn wgpu::WindowHandle>;

/// Batch marker: sample the blurred frame copy instead of an uploaded image.
const BACKDROP_TEXTURE: u64 = u64::MAX;
const INITIAL_VERTEX_BYTES: u64 = 1 << 16;
const INITIAL_INDEX_BYTES: u64 = 1 << 15;
const ATLAS_METADATA_LIMIT: usize = 16_384;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Vertex {
    pos: [f32; 2],
    shape: [f32; 4],
    radii: [f32; 4],
    color: [f32; 4],
    color2: [f32; 4],
    gradient_color: [f32; 4],
    effect: [f32; 4],
    extra: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Globals {
    viewport: [f32; 2],
    aa: f32,
    srgb_target: f32,
}

#[derive(Debug, Clone, Copy)]
struct Batch {
    scissor: [u32; 4],
    start: u32,
    end: u32,
    texture_id: Option<u64>,
}

struct GpuImage {
    _texture: Option<wgpu::Texture>,
    _view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    size: (u32, u32),
    residency: ImageResidency,
    last_used: u64,
}

enum Target {
    Surface {
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
    },
    Offscreen {
        texture: wgpu::Texture,
        view: wgpu::TextureView,
    },
}

/// Device-dependent GPU objects; rebuilt wholesale on recovery.
struct DeviceState {
    adapter_info: wgpu::AdapterInfo,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    #[cfg(feature = "vector-mesh")]
    msaa_pipeline: Option<wgpu::RenderPipeline>,
    bind_group: wgpu::BindGroup,
    image_layout: wgpu::BindGroupLayout,
    atlas_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    image_sampler: wgpu::Sampler,
    _dummy_image: wgpu::Texture,
    uniform_buf: wgpu::Buffer,
    atlas_tex: wgpu::Texture,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    format: wgpu::TextureFormat,
    /// The target can be copied from, which backdrop blur needs.
    copy_src: bool,
}

pub struct GpuBackend {
    instance: wgpu::Instance,
    window: Option<SharedWindow>,
    target: Option<Target>,
    dev: DeviceState,
    lost: Arc<AtomicBool>,
    vsync: bool,

    width: u32,
    height: u32,
    scale: f32,
    clear_color: Color,

    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    batches: Vec<Batch>,
    clip_stack: Vec<Option<Rect>>,
    images: HashMap<u64, GpuImage>,
    resource_budget: GpuResourceBudget,
    owned_image_bytes: u64,
    cache_evictions: u64,
    use_clock: u64,
    backdrop: Option<(BackdropBlur, wgpu::BindGroup)>,
    #[cfg(feature = "vector-mesh")]
    msaa_limit: u64,
    #[cfg(feature = "vector-mesh")]
    msaa_target: Option<(wgpu::Texture, wgpu::TextureView)>,

    packer: ShelfPacker,
    slots: HashMap<AtlasKey, Option<Slot>>,
    uploads: Vec<(Slot, Arc<Mask>)>,
    atlas_full: bool,
    icons: IconRasterCache,

    stats: RenderStats,
}

/// Every backend wgpu can use here: the fallback when the lean first choice finds no adapter.
const ALL_BACKENDS: wgpu::Backends = wgpu::Backends::PRIMARY.union(wgpu::Backends::GL);

/// The backends to try first. `WGPU_BACKEND` wins when set. On Windows the UI starts with
/// DX12 alone: enumerating Vulkan and GL as well loads every GPU's Vulkan and OpenGL driver
/// into the process (measured on a 2-GPU desktop: about 248 MB idle working set with all
/// backends, about 160-180 MB with DX12 alone).
fn first_backends() -> wgpu::Backends {
    wgpu::util::backend_bits_from_env().unwrap_or(if cfg!(windows) {
        wgpu::Backends::DX12
    } else {
        ALL_BACKENDS
    })
}

fn create_instance(backends: wgpu::Backends) -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..Default::default()
    })
}

fn color_f32(c: Color) -> [f32; 4] {
    c.to_f32_rgba()
}

fn srgb_to_linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

impl DeviceState {
    fn create(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'static>>,
        lost: &Arc<AtomicBool>,
    ) -> Result<Self, String> {
        // UI drawing is light: prefer the integrated GPU so the discrete GPU's VRAM
        // stays free for models and renders. `WGPU_POWER_PREF=high` overrides this.
        let preferred =
            wgpu::util::power_preference_from_env().unwrap_or(wgpu::PowerPreference::LowPower);
        let request = |power_preference| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference,
                force_fallback_adapter: false,
                compatible_surface: surface,
            }))
        };
        let adapter = if let Ok(name) = std::env::var("KATHAMO_GPU_ADAPTER") {
            let name = name.trim().to_ascii_lowercase();
            if name.is_empty() {
                return Err("KATHAMO_GPU_ADAPTER must not be empty".into());
            }
            let mut matches = instance
                .enumerate_adapters(wgpu::Backends::all())
                .into_iter()
                .filter(|adapter| {
                    adapter.get_info().name.to_ascii_lowercase().contains(&name)
                        && surface.is_none_or(|surface| adapter.is_surface_supported(surface))
                });
            let selected = matches
                .next()
                .ok_or_else(|| format!("No compatible GPU matches '{name}'"))?;
            if matches.next().is_some() {
                return Err(format!(
                    "Multiple GPUs match '{name}'; specify a more precise adapter name or backend"
                ));
            }
            selected
        } else {
            request(preferred)
                .or_else(|| request(wgpu::PowerPreference::HighPerformance))
                .or_else(|| {
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        force_fallback_adapter: true,
                        compatible_surface: surface,
                    }))
                })
                .ok_or_else(|| "no compatible GPU adapter found".to_string())?
        };

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("kolpona-ui-device"),
                required_features: wgpu::Features::empty(),
                required_limits:
                    wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("request_device failed: {e}"))?;

        // Never panic on GPU errors: flag the device as lost so the app can fall back.
        let flag = lost.clone();
        device.on_uncaptured_error(Box::new(move |e| {
            eprintln!("[kolpona-gpu] uncaptured GPU error: {e}");
            flag.store(true, Ordering::SeqCst);
        }));
        let flag = lost.clone();
        device.set_device_lost_callback(move |reason, msg| {
            if reason == wgpu::DeviceLostReason::Dropped {
                return; // normal shutdown, not a loss
            }
            eprintln!("[kolpona-gpu] device lost ({reason:?}): {msg}");
            flag.store(true, Ordering::SeqCst);
        });

        let copy_src = surface.is_none_or(|s| {
            s.get_capabilities(&adapter)
                .usages
                .contains(wgpu::TextureUsages::COPY_SRC)
        });
        let format = match surface {
            Some(s) => {
                let caps = s.get_capabilities(&adapter);
                caps.formats
                    .iter()
                    .copied()
                    .find(|f| !f.is_srgb())
                    .or_else(|| caps.formats.first().copied())
                    .ok_or_else(|| "surface reports no supported formats".to_string())?
            }
            None => wgpu::TextureFormat::Rgba8Unorm,
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kolpona-ui-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kolpona-ui-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kolpona-ui-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kolpona-ui-atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
        // Glyph quads are pixel-aligned 1:1 with physical pixels, so nearest is exact.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kolpona-ui-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let image_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kathamo-image-linear-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let dummy_image = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kathamo-image-placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &dummy_image,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let dummy_view = dummy_image.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kolpona-ui-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&dummy_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&image_sampler),
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kolpona-ui-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        let attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x4, 2 => Float32x4,
            3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
            6 => Float32x4, 7 => Float32x2
        ];
        let make_pipeline = |count| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("kolpona-ui-pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_main",
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count,
                    ..Default::default()
                },
                multiview: None,
                cache: None,
            })
        };

        let pipeline = make_pipeline(1);
        #[cfg(feature = "vector-mesh")]
        let msaa_pipeline = adapter
            .get_texture_format_features(format)
            .flags
            .contains(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
            )
            .then(|| make_pipeline(4));

        let vbuf = Self::make_buffer(&device, INITIAL_VERTEX_BYTES, wgpu::BufferUsages::VERTEX);
        let ibuf = Self::make_buffer(&device, INITIAL_INDEX_BYTES, wgpu::BufferUsages::INDEX);

        Ok(Self {
            adapter_info: adapter.get_info(),
            device,
            queue,
            pipeline,
            #[cfg(feature = "vector-mesh")]
            msaa_pipeline,
            bind_group,
            image_layout: bgl,
            atlas_view,
            sampler,
            image_sampler,
            _dummy_image: dummy_image,
            uniform_buf,
            atlas_tex,
            vbuf,
            ibuf,
            format,
            copy_src,
        })
    }

    fn make_buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kolpona-ui-geometry"),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
}

impl GpuBackend {
    /// Creates a GPU backend that presents into an OS window's swapchain.
    pub fn new_for_window(window: SharedWindow, width: u32, height: u32) -> Result<Self, String> {
        Self::init(Some(window), width, height)
    }

    /// Creates a GPU backend that renders into an offscreen texture (no window).
    pub fn new_headless(width: u32, height: u32) -> Result<Self, String> {
        Self::init(None, width, height)
    }

    /// Safely attempts to create a headless GPU backend, returning Err instead of panicking if no adapter is found.
    pub fn try_new() -> Result<Self, String> {
        Self::new_headless(1440, 900)
    }

    /// Convenience default constructor (headless 1440x900).
    pub fn new() -> Self {
        Self::new_headless(1440, 900).unwrap_or_else(|e| {
            panic!("failed to initialize GPU backend: {e}");
        })
    }
}

impl Default for GpuBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuBackend {
    fn init(window: Option<SharedWindow>, width: u32, height: u32) -> Result<Self, String> {
        let lost = Arc::new(AtomicBool::new(false));
        let first = first_backends();
        let instance = create_instance(first);
        let (instance, (dev, target)) = match Self::create_device_and_target(
            &instance,
            window.as_ref(),
            &lost,
            width,
            height,
            true,
        ) {
            Ok(made) => (instance, made),
            // The lean choice found no adapter (no DX12 driver, a VM, a remote session):
            // try every backend before giving up, unless the user pinned one.
            Err(first_error)
                if first != ALL_BACKENDS && wgpu::util::backend_bits_from_env().is_none() =>
            {
                let instance = create_instance(ALL_BACKENDS);
                let made = Self::create_device_and_target(
                    &instance,
                    window.as_ref(),
                    &lost,
                    width,
                    height,
                    true,
                )
                .map_err(|e| format!("{first_error}; with every backend: {e}"))?;
                (instance, made)
            }
            Err(error) => return Err(error),
        };
        Ok(Self {
            instance,
            window,
            target: Some(target),
            dev,
            lost,
            vsync: true,
            width,
            height,
            scale: 1.0,
            clear_color: Color::rgb(15, 18, 25),
            vertices: Vec::with_capacity(16 * 1024),
            indices: Vec::with_capacity(24 * 1024),
            batches: Vec::new(),
            clip_stack: Vec::new(),
            images: HashMap::new(),
            resource_budget: GpuResourceBudget::default(),
            owned_image_bytes: 0,
            cache_evictions: 0,
            use_clock: 0,
            backdrop: None,
            #[cfg(feature = "vector-mesh")]
            msaa_limit: 0,
            #[cfg(feature = "vector-mesh")]
            msaa_target: None,
            packer: ShelfPacker::default(),
            slots: HashMap::new(),
            uploads: Vec::new(),
            atlas_full: false,
            icons: IconRasterCache::new(),
            stats: RenderStats {
                backend: Some(BackendKind::HardwareGpu),
                ..Default::default()
            },
        })
    }

    fn create_device_and_target(
        instance: &wgpu::Instance,
        window: Option<&SharedWindow>,
        lost: &Arc<AtomicBool>,
        width: u32,
        height: u32,
        vsync: bool,
    ) -> Result<(DeviceState, Target), String> {
        match window {
            Some(win) => {
                let surface = instance
                    .create_surface(win.clone())
                    .map_err(|e| format!("create_surface failed: {e}"))?;
                let dev = DeviceState::create(instance, Some(&surface), lost)?;
                let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
                if dev.copy_src {
                    usage |= wgpu::TextureUsages::COPY_SRC;
                }
                let config = wgpu::SurfaceConfiguration {
                    usage,
                    format: dev.format,
                    width: width.max(1),
                    height: height.max(1),
                    present_mode: if vsync {
                        wgpu::PresentMode::AutoVsync
                    } else {
                        wgpu::PresentMode::AutoNoVsync
                    },
                    desired_maximum_frame_latency: 2,
                    alpha_mode: wgpu::CompositeAlphaMode::Auto,
                    view_formats: vec![],
                };
                surface.configure(&dev.device, &config);
                Ok((dev, Target::Surface { surface, config }))
            }
            None => {
                let dev = DeviceState::create(instance, None, lost)?;
                let (texture, view) = Self::make_offscreen(&dev, width, height);
                Ok((dev, Target::Offscreen { texture, view }))
            }
        }
    }

    fn make_offscreen(
        dev: &DeviceState,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = dev.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kolpona-ui-offscreen"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: dev.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        (texture, view)
    }

    /// Human readable adapter description, e.g. "NVIDIA GeForce RTX 3060 (Dx12)".
    pub fn adapter_summary(&self) -> String {
        let info = &self.dev.adapter_info;
        format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type)
    }

    pub fn is_headless(&self) -> bool {
        matches!(self.target, Some(Target::Offscreen { .. }))
    }

    pub fn is_device_lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }

    /// Enables or disables vsync for window presentation (takes effect on next resize/configure).
    pub fn set_vsync(&mut self, vsync: bool) {
        self.vsync = vsync;
        if let Some(Target::Surface { surface, config }) = &mut self.target {
            config.present_mode = if vsync {
                wgpu::PresentMode::AutoVsync
            } else {
                wgpu::PresentMode::AutoNoVsync
            };
            surface.configure(&self.dev.device, config);
        }
    }

    /// Forces a **real** device loss by destroying the wgpu device (equivalent to a
    /// driver reset / TDR from the application's point of view).
    pub fn simulate_device_loss(&mut self) {
        self.dev.device.destroy();
        self.lost.store(true, Ordering::SeqCst);
    }

    /// Device and queue used for zero-copy application-owned wgpu viewport textures.
    /// External views must originate from this device; other Vulkan/DX12 devices need an explicit import/copy.
    pub fn device(&self) -> &wgpu::Device {
        &self.dev.device
    }
    pub fn queue(&self) -> &wgpu::Queue {
        &self.dev.queue
    }

    /// Estimate live renderer-owned allocation sizes, not physical VRAM residency.
    /// External textures, driver overhead and swapchain allocation are not counted.
    pub fn resource_stats(&self) -> GpuResourceStats {
        let mut stats = GpuResourceStats {
            owned_image_bytes: self.owned_image_bytes,
            cache_evictions: self.cache_evictions,
            vertex_buffer_bytes: self.dev.vbuf.size(),
            index_buffer_bytes: self.dev.ibuf.size(),
            atlas_bytes: u64::from(ATLAS_SIZE) * u64::from(ATLAS_SIZE),
            backdrop_bytes: self.backdrop.as_ref().map_or(0, |(blur, _)| {
                let (w, h) = blur.size();
                self.backdrop_bytes(w, h)
            }),
            offscreen_bytes: if self.is_headless() {
                self.target_bytes(self.width, self.height)
            } else {
                0
            },
            ..GpuResourceStats::default()
        };
        #[cfg(feature = "vector-mesh")]
        {
            stats.offscreen_bytes = stats.offscreen_bytes.saturating_add(self.mesh_msaa_bytes());
        }
        for image in self.images.values() {
            if image._texture.is_some() {
                stats.owned_images += 1;
                if image.residency != ImageResidency::Pinned {
                    stats.cached_images += 1;
                    stats.cached_image_bytes = stats.cached_image_bytes.saturating_add(
                        resources::image_bytes(image.size.0, image.size.1).unwrap_or(0),
                    );
                }
            } else {
                stats.external_views += 1;
            }
        }
        stats
    }

    /// Opt into 4x hardware multisampling for the entire frame, with a strict
    /// additional attachment byte budget. Zero disables and releases it.
    /// A resize beyond the budget uses the original single-sample path.
    #[cfg(feature = "vector-mesh")]
    pub fn set_mesh_msaa_budget(&mut self, bytes: u64) -> Result<(), String> {
        if bytes > 0 && self.dev.msaa_pipeline.is_none() {
            return Err("4x MSAA unsupported on this target".into());
        }
        self.msaa_limit = bytes;
        self.prepare_msaa();
        Ok(())
    }
    #[cfg(feature = "vector-mesh")]
    pub fn mesh_msaa_bytes(&self) -> u64 {
        self.msaa_target.as_ref().map_or(0, |(t, _)| {
            u64::from(t.width()) * u64::from(t.height()) * 16
        })
    }
    #[cfg(feature = "vector-mesh")]
    fn prepare_msaa(&mut self) {
        let bytes = u64::from(self.width)
            .saturating_mul(u64::from(self.height))
            .saturating_mul(16);
        if self.msaa_limit == 0
            || bytes > self.msaa_limit
            || bytes == 0
            || self.dev.msaa_pipeline.is_none()
            || self.is_device_lost()
        {
            self.msaa_target = None;
            return;
        }
        if self
            .msaa_target
            .as_ref()
            .is_some_and(|(t, _)| t.width() == self.width && t.height() == self.height)
        {
            return;
        }
        self.msaa_target = None;
        let t = self.dev.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kathamo-msaa"),
            size: wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 4,
            dimension: wgpu::TextureDimension::D2,
            format: self.dev.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let v = t.create_view(&Default::default());
        self.msaa_target = Some((t, v));
    }

    pub fn resource_budget(&self) -> GpuResourceBudget {
        self.resource_budget
    }

    /// Change budget between frames. Existing application images are never
    /// silently evicted; callers must remove unneeded images before lowering limits.
    pub fn set_resource_budget(&mut self, budget: GpuResourceBudget) -> Result<(), String> {
        let stats = self.resource_stats();
        resources::image_admission(stats.owned_image_bytes, 0, 0, budget.max_owned_image_bytes)?;
        resources::geometry_capacity(
            (stats.vertex_buffer_bytes, stats.index_buffer_bytes),
            (0, 0),
            self.dev.device.limits().max_buffer_size,
            budget.max_geometry_bytes,
        )?;
        if budget
            .max_backdrop_bytes
            .is_some_and(|max| stats.backdrop_bytes > max)
        {
            self.backdrop = None;
        }
        self.resource_budget = budget;
        Ok(())
    }

    fn eviction_candidates(
        &self,
        exclude: Option<u64>,
    ) -> impl Iterator<Item = EvictionCandidate> + '_ {
        self.images.iter().filter_map(move |(&id, image)| {
            if Some(id) == exclude
                || image._texture.is_none()
                || image.residency == ImageResidency::Pinned
            {
                return None;
            }
            Some(EvictionCandidate {
                id,
                bytes: resources::image_bytes(image.size.0, image.size.1)?,
                residency: image.residency,
                last_used: image.last_used,
            })
        })
    }

    fn evict_images(&mut self, ids: &[u64]) {
        for &id in ids {
            self.remove_image(id);
            self.cache_evictions = self.cache_evictions.saturating_add(1);
        }
    }

    /// Apply an opt-in profile between frames. Only explicitly cached images
    /// may be evicted. A rejected transition leaves the current budget intact.
    pub fn apply_rendering_profile(&mut self, profile: RenderingProfile) -> Result<(), String> {
        if self.is_device_lost() {
            return Err("cannot change GPU profile on a lost device".into());
        }
        let budget = profile.budget();
        let victims = resources::eviction_plan(
            self.owned_image_bytes,
            0,
            0,
            budget.max_owned_image_bytes,
            ImageResidency::Pinned,
            self.eviction_candidates(None),
        )?;
        resources::geometry_capacity(
            (INITIAL_VERTEX_BYTES, INITIAL_INDEX_BYTES),
            (0, 0),
            self.dev.device.limits().max_buffer_size,
            budget.max_geometry_bytes,
        )?;
        if budget
            .max_geometry_bytes
            .is_some_and(|limit| self.dev.vbuf.size().saturating_add(self.dev.ibuf.size()) > limit)
        {
            self.trim_transient_resources();
        }
        self.evict_images(&victims);
        self.set_resource_budget(budget)
    }

    /// Feed an authoritative monitor update between frames (not once per draw).
    /// The policy retains the previous active profile if a transition is rejected.
    pub fn observe_resource_pressure(
        &mut self,
        policy: &mut AdaptiveProfile,
        pressure: ResourcePressure,
    ) -> Result<RenderingProfile, String> {
        let next = policy.observe(pressure);
        if next != policy.active() || self.resource_budget != next.budget() {
            self.apply_rendering_profile(next)?;
            policy.applied(next);
        }
        Ok(policy.active())
    }

    /// Apply a sequenced observation from a host resource monitor between frames.
    /// Repeated redraws with the same observation do not advance recovery hysteresis.
    pub fn observe_resource_sample(
        &mut self,
        policy: &mut AdaptiveProfile,
        sample: crate::resources::ResourceSample,
    ) -> Result<RenderingProfile, String> {
        let next = policy.observe_sample(sample);
        if next != policy.active() || self.resource_budget != next.budget() {
            self.apply_rendering_profile(next)?;
            policy.applied(next);
        }
        Ok(policy.active())
    }

    /// Query cache residency before re-uploading a decoded preview.
    pub fn contains_image(&self, id: u64) -> bool {
        self.images.contains_key(&id)
    }

    /// Explicit memory-pressure hook, called only between completed frames.
    /// Releases optional blur and CPU caches, shrinks geometry buffers, preserves images.
    pub fn trim_transient_resources(&mut self) {
        self.backdrop = None;
        self.reset_atlas();
        self.icons.clear_rasters();
        self.vertices.clear();
        self.indices.clear();
        self.batches.clear();
        self.clip_stack.clear();
        self.vertices.shrink_to(1024);
        self.indices.shrink_to(1536);
        self.batches.shrink_to(64);
        self.clip_stack.shrink_to(16);
        self.slots.shrink_to(256);
        self.uploads.shrink_to(64);
        if !self.is_device_lost() {
            if self.dev.vbuf.size() > INITIAL_VERTEX_BYTES {
                self.dev.vbuf = DeviceState::make_buffer(
                    &self.dev.device,
                    INITIAL_VERTEX_BYTES,
                    wgpu::BufferUsages::VERTEX,
                );
            }
            if self.dev.ibuf.size() > INITIAL_INDEX_BYTES {
                self.dev.ibuf = DeviceState::make_buffer(
                    &self.dev.device,
                    INITIAL_INDEX_BYTES,
                    wgpu::BufferUsages::INDEX,
                );
            }
        }
    }

    fn target_bytes(&self, w: u32, h: u32) -> u64 {
        let bytes = self.dev.format.block_copy_size(None).unwrap_or(4);
        u64::from(w.max(1))
            .saturating_mul(u64::from(h.max(1)))
            .saturating_mul(u64::from(bytes))
    }

    fn backdrop_bytes(&self, w: u32, h: u32) -> u64 {
        BackdropBlur::texture_bytes(w, h, self.dev.format.block_copy_size(None).unwrap_or(4))
    }

    /// Register an existing shader-readable RGBA GPU texture view, without copying its pixels.
    /// Re-register views after a device-loss recovery.
    pub fn register_external_view(&mut self, id: u64, view: wgpu::TextureView) {
        if id == BACKDROP_TEXTURE {
            return;
        } // internal batch marker, never an application texture
        let bind_group = self.make_image_bind_group(&view);
        self.remove_image(id);
        self.images.insert(
            id,
            GpuImage {
                _texture: None,
                _view: view,
                bind_group,
                size: (0, 0),
                residency: ImageResidency::Pinned,
                last_used: self.use_clock,
            },
        );
    }

    fn make_image_bind_group(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.dev
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("kathamo-image-bind-group"),
                layout: &self.dev.image_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.dev.uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.dev.atlas_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.dev.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.dev.image_sampler),
                    },
                ],
            })
    }

    /// Upload an RGBA8 frame (paint layer, decoded image or video preview) to a sampled GPU texture.
    /// Call again with the same ID to update the frame. Does not upload on every UI redraw.
    pub fn upload_rgba8_image(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), String> {
        self.upload_image_with_residency(id, width, height, rgba, ImageResidency::Pinned)
    }

    /// Upload an explicitly disposable cached image. Call between frames;
    /// the consumer must re-upload an evicted image when it is needed again.
    pub fn upload_cached_rgba8_image(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
        residency: ImageResidency,
    ) -> Result<(), String> {
        if residency == ImageResidency::Pinned {
            return Err("use upload_rgba8_image for pinned resources".into());
        }
        if self
            .images
            .get(&id)
            .is_some_and(|image| image.residency == ImageResidency::Pinned)
        {
            return Err("cannot replace a pinned image with a disposable cache entry".into());
        }
        self.upload_image_with_residency(id, width, height, rgba, residency)
    }

    fn upload_image_with_residency(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
        residency: ImageResidency,
    ) -> Result<(), String> {
        if width == 0
            || height == 0
            || (width as usize)
                .checked_mul(height as usize)
                .and_then(|x| x.checked_mul(4))
                != Some(rgba.len())
        {
            return Err("RGBA8 image length must be width * height * 4".into());
        }

        if id == BACKDROP_TEXTURE {
            return Err("image ID is reserved for the backdrop renderer".into());
        }
        let max_dim = self.dev.device.limits().max_texture_dimension_2d;
        if width > max_dim || height > max_dim {
            return Err(format!(
                "RGBA8 texture dimensions exceed device limit {max_dim}"
            ));
        }
        let requested = resources::image_bytes(width, height).ok_or("RGBA8 byte count overflow")?;
        let replaced = self
            .images
            .get(&id)
            .filter(|i| i._texture.is_some())
            .and_then(|i| resources::image_bytes(i.size.0, i.size.1))
            .unwrap_or(0);
        // Same-size updates do not allocate. Admission applies before new allocation
        // and leaves the original texture intact when rejected.
        let victims = resources::eviction_plan(
            self.owned_image_bytes,
            replaced,
            requested,
            self.resource_budget.max_owned_image_bytes,
            residency,
            self.eviction_candidates(Some(id)),
        )?;
        self.evict_images(&victims);
        let projected = resources::image_admission(
            self.owned_image_bytes,
            replaced,
            requested,
            self.resource_budget.max_owned_image_bytes,
        )?;
        self.use_clock = self.use_clock.saturating_add(1);

        // Update in place for video frames and painting; only reallocate on resize.
        if let Some(existing) = self.images.get_mut(&id) {
            if existing.size == (width, height) {
                if let Some(texture) = &existing._texture {
                    self.dev.queue.write_texture(
                        wgpu::ImageCopyTexture {
                            texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        rgba,
                        wgpu::ImageDataLayout {
                            offset: 0,
                            bytes_per_row: Some(width * 4),
                            rows_per_image: Some(height),
                        },
                        wgpu::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                    );
                    existing.residency = residency;
                    existing.last_used = self.use_clock;
                    return Ok(());
                }
            }
        }
        let texture = self.dev.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kathamo-application-rgba"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.dev.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.make_image_bind_group(&view);
        self.images.insert(
            id,
            GpuImage {
                _texture: Some(texture),
                _view: view,
                bind_group,
                size: (width, height),
                residency,
                last_used: self.use_clock,
            },
        );
        self.owned_image_bytes = projected;
        Ok(())
    }

    pub fn remove_image(&mut self, id: u64) {
        if let Some(image) = self.images.remove(&id) {
            if image._texture.is_some() {
                self.owned_image_bytes = self.owned_image_bytes.saturating_sub(
                    resources::image_bytes(image.size.0, image.size.1).unwrap_or(0),
                );
            }
        }
    }

    /// Number of glyph/icon rasters resident in the atlas.
    pub fn atlas_entries(&self) -> usize {
        self.slots.values().filter(|s| s.is_some()).count()
    }

    fn resize_target(&mut self, width: u32, height: u32) {
        match &mut self.target {
            Some(Target::Surface { surface, config }) => {
                if width > 0 && height > 0 && (config.width != width || config.height != height) {
                    config.width = width;
                    config.height = height;
                    surface.configure(&self.dev.device, config);
                }
            }
            Some(Target::Offscreen { .. }) => {
                let (texture, view) = Self::make_offscreen(&self.dev, width, height);
                self.target = Some(Target::Offscreen { texture, view });
            }
            None => {}
        }
    }

    fn reset_atlas(&mut self) {
        self.packer = ShelfPacker::default();
        self.slots.clear();
        self.uploads.clear();
        self.atlas_full = false;
    }

    // ---------------------------------------------------------------- tessellation

    fn current_scissor(&self) -> [u32; 4] {
        let s = self.scale;
        let full = Rect::from_min_size(
            Vec2::ZERO,
            Vec2::new(self.width as f32 / s, self.height as f32 / s),
        );
        let Some(r) = self.clip_stack.last().copied().unwrap_or(Some(full)) else {
            return [0; 4];
        };
        if r.width() <= 0.0 || r.height() <= 0.0 {
            return [0; 4];
        }
        let x0 = (r.min.x * s).floor().clamp(0.0, self.width as f32) as u32;
        let y0 = (r.min.y * s).floor().clamp(0.0, self.height as f32) as u32;
        let x1 = (r.max.x * s).ceil().clamp(0.0, self.width as f32) as u32;
        let y1 = (r.max.y * s).ceil().clamp(0.0, self.height as f32) as u32;
        [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)]
    }

    fn start_batch(&mut self) {
        let start = self.indices.len() as u32;
        let scissor = self.current_scissor();
        if let Some(last) = self.batches.last_mut() {
            if last.end == last.start {
                last.scissor = scissor;
                last.texture_id = None;
                return;
            }
        }
        self.batches.push(Batch {
            scissor,
            start,
            end: start,
            texture_id: None,
        });
    }

    fn start_image_batch(&mut self, texture_id: u64) {
        self.start_batch();
        if let Some(batch) = self.batches.last_mut() {
            batch.texture_id = Some(texture_id);
        }
    }

    fn push_quad(&mut self, corners: [Vec2; 4], template: Vertex, uvs: Option<[[f32; 2]; 4]>) {
        let base = self.vertices.len() as u32;
        for (i, c) in corners.iter().enumerate() {
            let mut v = template;
            v.pos = [c.x, c.y];
            if let Some(uv) = uvs {
                v.shape = [uv[i][0], uv[i][1], 0.0, 0.0];
            }
            self.vertices.push(v);
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        if let Some(b) = self.batches.last_mut() {
            b.end = self.indices.len() as u32;
        }
    }

    fn tess_rect(&mut self, rect: Rect, fill: Color, radius: CornerRadius, stroke: Stroke) {
        let bw = if stroke.color.a > 0 {
            stroke.width.max(0.0)
        } else {
            0.0
        };
        if fill.a == 0 && bw == 0.0 {
            return;
        }
        let aa = 1.0 / self.scale;
        let min = rect.min - Vec2::splat(aa);
        let max = rect.max + Vec2::splat(aa);
        let center = rect.center();
        let half = rect.size() * 0.5;
        let template = Vertex {
            pos: [0.0; 2],
            shape: [center.x, center.y, half.x, half.y],
            radii: [
                radius.top_left,
                radius.top_right,
                radius.bottom_right,
                radius.bottom_left,
            ],
            color: color_f32(fill),
            color2: color_f32(stroke.color),
            gradient_color: color_f32(fill),
            effect: [0.0; 4],
            extra: [bw, 0.0],
        };
        self.push_quad(
            [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
            template,
            None,
        );
    }

    fn tess_surface(
        &mut self,
        rect: Rect,
        fill_top: Color,
        fill_bottom: Color,
        radius: CornerRadius,
        stroke: Stroke,
        rim_strength: f32,
    ) {
        let bw = if stroke.color.a > 0 {
            stroke.width.max(0.0)
        } else {
            0.0
        };
        if fill_top.a == 0 && fill_bottom.a == 0 && bw == 0.0 {
            return;
        }
        let aa = 1.0 / self.scale;
        let min = rect.min - Vec2::splat(aa);
        let max = rect.max + Vec2::splat(aa);
        let center = rect.center();
        let half = rect.size() * 0.5;
        self.push_quad(
            [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
            Vertex {
                pos: [0.0; 2],
                shape: [center.x, center.y, half.x, half.y],
                radii: [
                    radius.top_left,
                    radius.top_right,
                    radius.bottom_right,
                    radius.bottom_left,
                ],
                color: color_f32(fill_top),
                color2: color_f32(stroke.color),
                gradient_color: color_f32(fill_bottom),
                effect: [0.0, rim_strength.clamp(0.0, 1.0), 0.0, 0.0],
                extra: [bw, 4.0],
            },
            None,
        );
    }

    fn tess_soft_shadow(
        &mut self,
        rect: Rect,
        radius: CornerRadius,
        color: Color,
        offset: Vec2,
        blur: f32,
        spread: f32,
    ) {
        if color.a == 0 {
            return;
        }
        let blur = blur.clamp(0.5, 64.0);
        let spread = spread.clamp(-32.0, 32.0);
        let min = rect.min + offset - Vec2::splat(spread);
        let max = rect.max + offset + Vec2::splat(spread);
        if min.x >= max.x || min.y >= max.y {
            return;
        }
        let center = (min + max) * 0.5;
        let half = (max - min) * 0.5;
        let pad = blur + 1.0 / self.scale;
        let qmin = min - Vec2::splat(pad);
        let qmax = max + Vec2::splat(pad);
        self.push_quad(
            [
                qmin,
                Vec2::new(qmax.x, qmin.y),
                qmax,
                Vec2::new(qmin.x, qmax.y),
            ],
            Vertex {
                pos: [0.0; 2],
                shape: [center.x, center.y, half.x, half.y],
                radii: [
                    (radius.top_left + spread).max(0.0),
                    (radius.top_right + spread).max(0.0),
                    (radius.bottom_right + spread).max(0.0),
                    (radius.bottom_left + spread).max(0.0),
                ],
                color: color_f32(color),
                color2: [0.0; 4],
                gradient_color: [0.0; 4],
                effect: [blur, 0.0, 0.0, 0.0],
                extra: [0.0, 5.0],
            },
            None,
        );
    }

    fn tess_image(&mut self, rect: Rect, uv_rect: Rect, tint: Color) {
        if tint.a == 0 {
            return;
        }
        let aa = 1.0 / self.scale;
        let min = rect.min - Vec2::splat(aa);
        let max = rect.max + Vec2::splat(aa);
        let center = rect.center();
        let half = rect.size() * 0.5;
        let template = Vertex {
            pos: [0.0; 2],
            shape: [center.x, center.y, half.x, half.y],
            radii: [0.0; 4],
            color: color_f32(tint),
            color2: [0.0; 4],
            gradient_color: [0.0; 4],
            effect: [0.0; 4],
            extra: [0.0, 3.0],
        };
        self.push_quad(
            [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
            template,
            Some([
                [uv_rect.min.x, uv_rect.min.y],
                [uv_rect.max.x, uv_rect.min.y],
                [uv_rect.max.x, uv_rect.max.y],
                [uv_rect.min.x, uv_rect.max.y],
            ]),
        );
    }

    fn tess_affine_image(&mut self, quad: crate::AffineImage, uv_rect: Rect, tint: Color) {
        if tint.a == 0 {
            return;
        }
        let template = Vertex {
            pos: [0.0; 2],
            shape: [0.0; 4],
            radii: [0.0; 4],
            color: color_f32(tint),
            color2: [0.0; 4],
            gradient_color: [0.0; 4],
            effect: [0.0; 4],
            extra: [0.0, 3.0],
        };
        self.push_quad(
            quad.corners(),
            template,
            Some([
                [uv_rect.min.x, uv_rect.min.y],
                [uv_rect.max.x, uv_rect.min.y],
                [uv_rect.max.x, uv_rect.max.y],
                [uv_rect.min.x, uv_rect.max.y],
            ]),
        );
    }

    #[cfg(feature = "vector-mesh")]
    fn tess_vector_mesh(
        &mut self,
        mesh: &crate::VectorMesh,
        transform: crate::VectorTransform,
        color: Color,
        gradient: Option<&crate::MeshGradient>,
    ) {
        if gradient.is_none() && color.a == 0 {
            return;
        }
        let Some(bounds) = mesh.transform_bounds(transform) else {
            return;
        };
        let view = Rect::from_min_size(
            Vec2::ZERO,
            Vec2::new(
                self.width as f32 / self.scale,
                self.height as f32 / self.scale,
            ),
        );
        if !bounds.intersects(view) {
            return;
        }
        if self.vertices.len() > u32::MAX as usize - mesh.points().len()
            || self.indices.len() > u32::MAX as usize - mesh.indices().len()
        {
            return;
        }
        let base = self.vertices.len() as u32;
        let mut template = Vertex {
            pos: [0.0; 2],
            shape: [0.0; 4],
            radii: [0.0; 4],
            color: color_f32(color),
            color2: [0.0; 4],
            gradient_color: [0.0; 4],
            effect: [0.0; 4],
            extra: [0.0, 7.0],
        };
        if let Some(g) = gradient {
            let (offsets, colors, spread, radial) = g.parameters();
            template.radii = offsets;
            template.color = colors[0];
            template.color2 = colors[1];
            template.gradient_color = colors[2];
            template.effect = colors[3];
            template.shape[2] = spread;
            template.extra = [radial, 8.0];
        }
        self.vertices.extend(mesh.points().iter().map(|&p| {
            let mut vertex = template;
            if let Some(g) = gradient {
                let q = g.coordinates(p);
                vertex.shape[0] = q.x;
                vertex.shape[1] = q.y;
            }
            let p = crate::VectorMesh::map(transform, p);
            vertex.pos = [p.x, p.y];
            vertex
        }));
        self.indices
            .extend(mesh.indices().iter().map(|&i| base + u32::from(i)));
        if let Some(b) = self.batches.last_mut() {
            b.end = self.indices.len() as u32;
        }
    }

    fn tess_backdrop(&mut self, rect: Rect, radius: CornerRadius, tint: Color) {
        if !self.dev.copy_src
            || self
                .resource_budget
                .max_backdrop_bytes
                .is_some_and(|limit| self.backdrop_bytes(self.width, self.height) > limit)
        {
            self.tess_rect(rect, tint.with_alpha(tint.a.max(235)), radius, Stroke::NONE);
            return;
        }
        let aa = 1.0 / self.scale;
        let (min, max) = (rect.min - Vec2::splat(aa), rect.max + Vec2::splat(aa));
        let (c, half) = (rect.center(), rect.size() * 0.5);
        let r = [
            radius.top_left,
            radius.top_right,
            radius.bottom_right,
            radius.bottom_left,
        ];
        let template = Vertex {
            pos: [0.0; 2],
            shape: [c.x, c.y, half.x, half.y],
            radii: r,
            color: color_f32(tint),
            color2: [0.0; 4],
            gradient_color: [0.0; 4],
            effect: [0.0; 4],
            extra: [0.0, 6.0],
        };
        self.start_image_batch(BACKDROP_TEXTURE);
        let corners = [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)];
        self.push_quad(corners, template, None);
        self.start_batch();
    }

    /// Creates (or resizes) the blur chain when this frame uses a backdrop.
    fn prepare_backdrop(&mut self) {
        if !self
            .batches
            .iter()
            .any(|b| b.texture_id == Some(BACKDROP_TEXTURE) && b.end > b.start)
        {
            self.backdrop = None;
            return;
        }
        let size = (self.width, self.height);
        if self
            .backdrop
            .as_ref()
            .is_some_and(|(b, _)| b.size() == size)
        {
            return;
        }
        let blur = BackdropBlur::new(&self.dev.device, self.dev.format, size.0, size.1);
        let bind = self.make_image_bind_group(blur.result());
        self.backdrop = Some((blur, bind));
    }

    fn tess_line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        if color.a == 0 {
            return;
        }
        let aa = 1.0 / self.scale;
        let hw = (width * 0.5).max(0.5 * aa);
        let delta = b - a;
        let len = delta.length();
        let dir = if len > 1e-4 {
            delta * (1.0 / len)
        } else {
            Vec2::new(1.0, 0.0)
        };
        let n = Vec2::new(-dir.y, dir.x);
        let ext = hw + aa;
        let a2 = a - dir * ext;
        let b2 = b + dir * ext;
        let template = Vertex {
            pos: [0.0; 2],
            shape: [a.x, a.y, b.x, b.y],
            radii: [hw, 0.0, 0.0, 0.0],
            color: color_f32(color),
            color2: [0.0; 4],
            gradient_color: [0.0; 4],
            effect: [0.0; 4],
            extra: [0.0, 2.0],
        };
        self.push_quad(
            [a2 + n * ext, b2 + n * ext, b2 - n * ext, a2 - n * ext],
            template,
            None,
        );
    }

    fn ensure_slot(
        &mut self,
        key: AtlasKey,
        mask: impl FnOnce(&mut Self) -> Option<Arc<Mask>>,
    ) -> Option<Slot> {
        if let Some(slot) = self.slots.get(&key) {
            return *slot;
        }
        if self.slots.len() >= ATLAS_METADATA_LIMIT {
            self.atlas_full = true;
            return None;
        }
        let slot = match mask(self) {
            None => None,
            Some(m) if m.width >= ATLAS_SIZE || m.height >= ATLAS_SIZE => None,
            Some(m) => match self.packer.alloc(m.width, m.height) {
                Some((x, y)) => {
                    let slot = Slot {
                        x,
                        y,
                        w: m.width,
                        h: m.height,
                        left: m.left,
                        top: m.top,
                    };
                    self.uploads.push((slot, m));
                    Some(slot)
                }
                None => {
                    self.atlas_full = true;
                    return None;
                }
            },
        };
        self.slots.insert(key, slot);
        slot
    }

    fn push_mask_quad(&mut self, slot: Slot, phys_x: f32, phys_y: f32, color: Color) {
        let s = self.scale;
        let min = Vec2::new(phys_x / s, phys_y / s);
        let max = Vec2::new((phys_x + slot.w as f32) / s, (phys_y + slot.h as f32) / s);
        let inv = 1.0 / ATLAS_SIZE as f32;
        let (u0, v0) = (slot.x as f32 * inv, slot.y as f32 * inv);
        let (u1, v1) = (
            (slot.x + slot.w) as f32 * inv,
            (slot.y + slot.h) as f32 * inv,
        );
        let template = Vertex {
            pos: [0.0; 2],
            shape: [0.0; 4],
            radii: [0.0; 4],
            color: color_f32(color),
            color2: [0.0; 4],
            gradient_color: [0.0; 4],
            effect: [0.0; 4],
            extra: [0.0, 1.0],
        };
        self.push_quad(
            [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
            template,
            Some([[u0, v0], [u1, v0], [u1, v1], [u0, v1]]),
        );
    }

    fn tess_text(&mut self, text_str: &str, pos: Vec2, size: f32, color: Color, face: Face) {
        self.tess_text_tracked(text_str, pos, size, color, face, 0.0);
    }

    fn tess_text_tracked(
        &mut self,
        text_str: &str,
        pos: Vec2,
        size: f32,
        color: Color,
        face: Face,
        tracking: f32,
    ) {
        if color.a == 0 {
            return;
        }
        let s = self.scale;
        let px = size * s;
        let Some(layout) = text::shared_layout(text_str, px, face) else {
            self.tess_bitmap_text(text_str, pos, size, color);
            return;
        };
        let origin_x = pos.x * s;
        let baseline = (pos.y * s + layout.cap_height).round();
        let tracking = text::effective_tracking(text_str, tracking * s);
        for (index, g) in layout.glyphs.iter().enumerate() {
            let glyph_x = if tracking == 0.0 {
                g.x
            } else {
                g.x + tracking * index as f32
            };
            let key = GlyphKey::new(g.font, g.id, px);
            let slot = self.ensure_slot(AtlasKey::Glyph(key), |_| {
                text::rasterize_glyph(key).map(Arc::new)
            });
            if let Some(slot) = slot {
                let x = (origin_x + glyph_x).round() + slot.left as f32;
                let y = (baseline + g.y).round() + slot.top as f32;
                self.push_mask_quad(slot, x, y, color);
            }
        }
    }

    /// Fallback when no outline fonts are installed: 5x7 bitmap glyphs as solid quads.
    fn tess_bitmap_text(&mut self, text_str: &str, pos: Vec2, size: f32, color: Color) {
        let cell = (size / 11.0).round().max(1.0);
        let mut x = pos.x;
        for ch in text_str.chars() {
            if let Some(glyph) = crate::cpu_font::glyph_for_char(ch) {
                for (col, &bits) in glyph.iter().enumerate() {
                    for row in 0..7 {
                        if bits & (1 << row) != 0 {
                            let r = Rect::from_min_size(
                                Vec2::new(x + col as f32 * cell, pos.y + row as f32 * cell),
                                Vec2::splat(cell),
                            );
                            self.tess_rect(r, color, CornerRadius::ZERO, Stroke::NONE);
                        }
                    }
                }
            }
            x += 6.0 * cell;
        }
    }

    fn tess_icon(&mut self, id: &'static str, svg: &'static str, rect: Rect, color: Color) {
        let s = self.scale;
        let key = IconKey {
            id,
            width: (rect.width() * s).round() as u32,
            height: (rect.height() * s).round() as u32,
        };
        if key.width >= ATLAS_SIZE || key.height >= ATLAS_SIZE || key.width == 0 || key.height == 0
        {
            return;
        }
        let slot = self.ensure_slot(AtlasKey::Icon(key), |this| this.icons.get(key, svg));
        if let Some(slot) = slot {
            self.push_mask_quad(
                slot,
                (rect.min.x * s).round(),
                (rect.min.y * s).round(),
                color,
            );
        }
    }

    fn tessellate(&mut self, buffer: &CommandBuffer) {
        self.vertices.clear();
        self.indices.clear();
        self.batches.clear();
        self.clip_stack.clear();
        self.start_batch();
        for (cmd, arena_text) in buffer.render_commands() {
            // Empty nested clips must still process stack changes, but need
            // neither tessellation nor glyph/texture atlas work.
            if !matches!(cmd, DrawCommand::ClipPush { .. } | DrawCommand::ClipPop)
                && self
                    .batches
                    .last()
                    .is_some_and(|b| b.scissor[2] == 0 || b.scissor[3] == 0)
            {
                continue;
            }
            match cmd {
                DrawCommand::Rect {
                    rect,
                    fill,
                    radius,
                    stroke,
                } => self.tess_rect(*rect, *fill, *radius, *stroke),
                DrawCommand::Surface {
                    rect,
                    fill_top,
                    fill_bottom,
                    radius,
                    stroke,
                    rim_strength,
                } => self.tess_surface(
                    *rect,
                    *fill_top,
                    *fill_bottom,
                    *radius,
                    *stroke,
                    *rim_strength,
                ),
                DrawCommand::SoftShadow {
                    rect,
                    radius,
                    color,
                    offset,
                    blur,
                    spread,
                } => self.tess_soft_shadow(*rect, *radius, *color, *offset, *blur, *spread),
                DrawCommand::Line { start, end, stroke } => {
                    self.tess_line(*start, *end, stroke.width, stroke.color)
                }
                DrawCommand::CubicBezier {
                    start,
                    ctrl1,
                    ctrl2,
                    end,
                    stroke,
                } => {
                    let mut points = cubic_points(*start, *ctrl1, *ctrl2, *end);
                    if let Some(mut previous) = points.next() {
                        for point in points {
                            self.tess_line(previous, point, stroke.width, stroke.color);
                            previous = point;
                        }
                    }
                }
                DrawCommand::Text {
                    text,
                    pos,
                    size,
                    color,
                    strong,
                } => self.tess_text(
                    arena_text.unwrap_or(text),
                    *pos,
                    *size,
                    *color,
                    Face::from_strong(*strong),
                ),
                DrawCommand::Code {
                    text,
                    pos,
                    size,
                    color,
                } => self.tess_text(text, *pos, *size, *color, Face::Mono),
                DrawCommand::StyledText {
                    text,
                    pos,
                    size,
                    color,
                    face,
                    tracking,
                } => self.tess_text_tracked(
                    arena_text.unwrap_or(text),
                    *pos,
                    *size,
                    *color,
                    *face,
                    *tracking,
                ),
                DrawCommand::Backdrop { rect, radius, tint } => {
                    self.tess_backdrop(*rect, *radius, *tint)
                }
                DrawCommand::Icon {
                    id,
                    svg,
                    rect,
                    color,
                } => self.tess_icon(id, svg, *rect, *color),
                DrawCommand::Image {
                    rect,
                    texture_id,
                    uv_rect,
                    tint,
                } => {
                    if let Some(image) = self.images.get_mut(texture_id) {
                        self.use_clock = self.use_clock.saturating_add(1);
                        image.last_used = self.use_clock;
                        self.start_image_batch(*texture_id);
                        self.tess_image(*rect, *uv_rect, *tint);
                        self.start_batch();
                    } else {
                        self.tess_rect(*rect, *tint, CornerRadius::ZERO, Stroke::NONE);
                    }
                }
                DrawCommand::AffineImage {
                    quad,
                    texture_id,
                    uv_rect,
                    tint,
                } => {
                    if let Some(image) = self.images.get_mut(texture_id) {
                        self.use_clock = self.use_clock.saturating_add(1);
                        image.last_used = self.use_clock;
                        self.start_image_batch(*texture_id);
                        self.tess_affine_image(*quad, *uv_rect, *tint);
                        self.start_batch();
                    }
                }
                #[cfg(feature = "vector-mesh")]
                DrawCommand::VectorMesh {
                    mesh,
                    transform,
                    color,
                } => self.tess_vector_mesh(mesh, *transform, *color, None),
                #[cfg(feature = "vector-mesh")]
                DrawCommand::GradientMesh {
                    mesh,
                    transform,
                    gradient,
                } => self.tess_vector_mesh(mesh, *transform, Color::WHITE, Some(gradient)),
                DrawCommand::ClipPush { rect } => {
                    let r = match self.clip_stack.last() {
                        Some(parent) => parent.and_then(|p| p.intersect(*rect)),
                        None => Some(*rect),
                    }
                    .filter(|r| r.width() > 0.0 && r.height() > 0.0);
                    self.clip_stack.push(r);
                    self.start_batch();
                }
                DrawCommand::ClipPop => {
                    self.clip_stack.pop();
                    self.start_batch();
                }
            }
        }
    }

    // ---------------------------------------------------------------- execution

    fn ensure_capacity(&mut self) -> Result<(), String> {
        let vbytes = (self.vertices.len() * std::mem::size_of::<Vertex>()) as u64;
        let ibytes = (self.indices.len() * 4) as u64;
        let current = (self.dev.vbuf.size(), self.dev.ibuf.size());
        let (vertex, index) = resources::geometry_capacity(
            current,
            (vbytes, ibytes),
            self.dev.device.limits().max_buffer_size,
            self.resource_budget.max_geometry_bytes,
        )?;
        if vertex != current.0 {
            self.dev.vbuf =
                DeviceState::make_buffer(&self.dev.device, vertex, wgpu::BufferUsages::VERTEX);
        }
        if index != current.1 {
            self.dev.ibuf =
                DeviceState::make_buffer(&self.dev.device, index, wgpu::BufferUsages::INDEX);
        }
        Ok(())
    }

    fn upload_atlas(&mut self) {
        for (slot, mask) in self.uploads.drain(..) {
            self.dev.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &self.dev.atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: slot.x,
                        y: slot.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &mask.data,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(slot.w),
                    rows_per_image: Some(slot.h),
                },
                wgpu::Extent3d {
                    width: slot.w,
                    height: slot.h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Records the frame. Each backdrop splits the pass: what is drawn so far is
    /// copied and blurred, then drawing resumes on top with `LoadOp::Load`.
    fn encode_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        frame: &wgpu::Texture,
    ) {
        let srgb = self.dev.format.is_srgb();
        let c = self.clear_color.to_f32_rgba();
        let conv = |v: f32| -> f64 {
            if srgb {
                srgb_to_linear(v as f64)
            } else {
                v as f64
            }
        };
        let mut load = wgpu::LoadOp::Clear(wgpu::Color {
            r: conv(c[0]),
            g: conv(c[1]),
            b: conv(c[2]),
            a: 1.0,
        });
        let cuts = self
            .batches
            .iter()
            .enumerate()
            .filter(|(_, b)| b.texture_id == Some(BACKDROP_TEXTURE))
            .map(|(i, _)| i);
        let mut from = 0;
        #[cfg(feature = "vector-mesh")]
        let msaa = self.msaa_target.as_ref().map(|(_, v)| v);
        #[cfg(not(feature = "vector-mesh"))]
        let msaa: Option<&wgpu::TextureView> = None;
        for cut in cuts.chain(std::iter::once(self.batches.len())) {
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("kolpona-ui-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa.unwrap_or(view),
                        resolve_target: msaa.map(|_| view),
                        ops: wgpu::Operations {
                            load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                self.draw_batches(&mut pass, from..cut);
            }
            if cut < self.batches.len() {
                if let Some((blur, _)) = &self.backdrop {
                    blur.run(encoder, frame);
                }
            }
            load = wgpu::LoadOp::Load;
            from = cut;
        }
    }

    fn draw_batches(&self, pass: &mut wgpu::RenderPass<'_>, range: std::ops::Range<usize>) {
        if self.indices.is_empty() || range.is_empty() {
            return;
        }
        #[cfg(feature = "vector-mesh")]
        let pipeline = if self.msaa_target.is_some() {
            self.dev
                .msaa_pipeline
                .as_ref()
                .unwrap_or(&self.dev.pipeline)
        } else {
            &self.dev.pipeline
        };
        #[cfg(not(feature = "vector-mesh"))]
        let pipeline = &self.dev.pipeline;
        pass.set_pipeline(pipeline);
        let vbytes = (self.vertices.len() * std::mem::size_of::<Vertex>()) as u64;
        let ibytes = (self.indices.len() * 4) as u64;
        pass.set_vertex_buffer(0, self.dev.vbuf.slice(..vbytes));
        pass.set_index_buffer(self.dev.ibuf.slice(..ibytes), wgpu::IndexFormat::Uint32);
        for b in &self.batches[range] {
            if b.end <= b.start || b.scissor[2] == 0 || b.scissor[3] == 0 {
                continue;
            }
            pass.set_scissor_rect(b.scissor[0], b.scissor[1], b.scissor[2], b.scissor[3]);
            let bind = match b.texture_id {
                Some(BACKDROP_TEXTURE) => self.backdrop.as_ref().map(|(_, g)| g),
                Some(id) => self.images.get(&id).map(|i| &i.bind_group),
                None => None,
            };
            pass.set_bind_group(0, bind.unwrap_or(&self.dev.bind_group), &[]);
            pass.draw_indexed(b.start..b.end, 0, 0..1);
        }
    }

    /// Reads back the last offscreen frame as 0xAARRGGBB pixels (headless mode only).
    pub fn read_pixels(&mut self) -> Result<Vec<u32>, String> {
        let Some(Target::Offscreen { texture, .. }) = &self.target else {
            return Err("read_pixels is only available for headless (offscreen) targets".into());
        };
        if self.is_device_lost() {
            return Err("GPU device lost".into());
        }
        let (w, h) = (self.width.max(1), self.height.max(1));
        let padded = (w * 4).div_ceil(256) * 256;
        let buffer = self.dev.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kolpona-ui-readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .dev
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &buffer,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.dev.queue.submit(Some(encoder.finish()));
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.dev.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("map failed: {e}"))?;
        let data = slice.get_mapped_range();
        let bgra = matches!(
            self.dev.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut out = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let row = &data[(y * padded) as usize..(y * padded + w * 4) as usize];
            for px in row.as_chunks::<4>().0 {
                let (r, g, b) = if bgra {
                    (px[2], px[1], px[0])
                } else {
                    (px[0], px[1], px[2])
                };
                out.push(0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32);
            }
        }
        drop(data);
        buffer.unmap();
        Ok(out)
    }
}

impl RenderBackend for GpuBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::HardwareGpu
    }

    fn set_scale_factor(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 && (scale - self.scale).abs() > f32::EPSILON {
            self.scale = scale;
            // Glyph rasters are size-specific; old entries stay valid but new sizes are added.
        }
    }

    fn begin_frame(&mut self, width: u32, height: u32, clear_color: Color) {
        if width != self.width || height != self.height {
            self.backdrop = None;
            self.width = width;
            self.height = height;
            if !self.is_device_lost() {
                self.resize_target(width, height);
            }
        }
        self.clear_color = clear_color;
        self.stats.draw_calls = 0;
        self.stats.primitives_count = 0;
        self.stats.vertices = 0;
    }

    fn submit(&mut self, buffer: &CommandBuffer) -> RenderStats {
        let start = Instant::now();
        self.tessellate(buffer);
        if self.atlas_full {
            // Atlas exhausted (e.g. many sizes after DPI changes): rebuild once from scratch.
            self.reset_atlas();
            self.tessellate(buffer);
        }
        self.stats.primitives_count = buffer.len();
        self.stats.vertices = self.vertices.len();
        self.stats.draw_calls = self.batches.iter().filter(|b| b.end > b.start).count();
        self.stats.frame_time_us = start.elapsed().as_micros() as u64;
        self.stats.backend = Some(BackendKind::HardwareGpu);
        self.stats
    }

    fn end_frame(&mut self) -> Result<RenderStats, String> {
        if self.is_device_lost() {
            return Err("GPU device lost; call recover() or fall back to CPU safe mode".into());
        }
        if self.width == 0 || self.height == 0 {
            return Ok(self.stats); // minimized: nothing to present
        }
        let start = Instant::now();
        self.upload_atlas();
        let globals = Globals {
            viewport: [
                self.width as f32 / self.scale,
                self.height as f32 / self.scale,
            ],
            aa: 1.0 / self.scale,
            srgb_target: if self.dev.format.is_srgb() { 1.0 } else { 0.0 },
        };
        self.dev
            .queue
            .write_buffer(&self.dev.uniform_buf, 0, bytemuck::bytes_of(&globals));
        self.ensure_capacity()?;
        if !self.vertices.is_empty() {
            self.dev
                .queue
                .write_buffer(&self.dev.vbuf, 0, bytemuck::cast_slice(&self.vertices));
            self.dev
                .queue
                .write_buffer(&self.dev.ibuf, 0, bytemuck::cast_slice(&self.indices));
        }

        self.prepare_backdrop();
        #[cfg(feature = "vector-mesh")]
        self.prepare_msaa();
        let mut encoder = self
            .dev
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kolpona-ui-frame"),
            });

        match &self.target {
            Some(Target::Surface { surface, config }) => {
                let frame = match surface.get_current_texture() {
                    Ok(f) => f,
                    Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => {
                        surface.configure(&self.dev.device, config);
                        surface
                            .get_current_texture()
                            .map_err(|e| format!("surface acquire failed after reconfigure: {e}"))?
                    }
                    Err(wgpu::SurfaceError::Timeout) => {
                        return Err("surface acquire timed out (frame skipped, unpresented)".into())
                    }
                    Err(e) => return Err(format!("surface acquire failed: {e}")),
                };
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                self.encode_pass(&mut encoder, &view, &frame.texture);
                self.dev.queue.submit(Some(encoder.finish()));
                frame.present();
            }
            Some(Target::Offscreen { view, texture }) => {
                self.encode_pass(&mut encoder, view, texture);
                let idx = self.dev.queue.submit(Some(encoder.finish()));
                // Wait for the GPU so headless timings include real GPU execution.
                self.dev.device.poll(wgpu::Maintain::wait_for(idx));
            }
            None => return Err("no render target".into()),
        }
        self.stats.frame_time_us += start.elapsed().as_micros() as u64;

        if self.is_device_lost() {
            return Err("GPU device lost during frame".into());
        }
        Ok(self.stats)
    }

    fn recover(&mut self) -> Result<(), String> {
        // Drop the old surface before creating a new swapchain for the same window.
        self.target = None;
        let lost = Arc::new(AtomicBool::new(false));
        let (dev, target) = Self::create_device_and_target(
            &self.instance,
            self.window.as_ref(),
            &lost,
            self.width,
            self.height,
            self.vsync,
        )?;
        #[cfg(feature = "vector-mesh")]
        {
            self.msaa_target = None;
        }
        self.dev = dev;
        self.target = Some(target);
        self.lost = lost;
        self.images.clear(); // Texture views belong to the old device; register again after recovery.
        self.owned_image_bytes = 0;
        self.backdrop = None;
        self.reset_atlas();
        Ok(())
    }
}

#[cfg(test)]
#[path = "gpu_backend_tests.rs"]
mod tests;
