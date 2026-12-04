//! GPU backend tests: real headless rendering, texture sampling and device-loss recovery.

use super::*;

fn headless() -> Option<GpuBackend> {
    match GpuBackend::new_headless(320, 200) {
        Ok(g) => {
            eprintln!("GPU test adapter: {}", g.adapter_summary());
            Some(g)
        }
        Err(e) => {
            assert!(
                std::env::var_os("KATHAMO_GPU_REQUIRED").is_none(),
                "Required GPU unavailable: {e}"
            );
            eprintln!("skipping GPU test: {e}");
            None
        }
    }
}

#[test]
fn gpu_backend_samples_application_rgba_texture() {
    let Some(mut gpu) = headless() else { return };
    let texels = [255u8, 0, 0, 255, 0, 255, 0, 255];
    gpu.upload_rgba8_image(77, 2, 1, &texels).unwrap();
    let mut commands = CommandBuffer::new();
    commands.push(DrawCommand::Image {
        rect: Rect::from_min_size(Vec2::ZERO, Vec2::new(320.0, 200.0)),
        texture_id: 77,
        uv_rect: Rect::from_min_max(Vec2::ZERO, Vec2::new(1.0, 1.0)),
        tint: Color::WHITE,
    });
    gpu.begin_frame(320, 200, Color::BLACK);
    gpu.submit(&commands);
    gpu.end_frame().unwrap();
    let pixels = gpu.read_pixels().unwrap();
    assert_eq!(pixels[100 * 320 + 60], 0xFFFF_0000);
    assert_eq!(pixels[100 * 320 + 260], 0xFF00_FF00);
    gpu.upload_rgba8_image(77, 2, 1, &texels).unwrap();
    assert_eq!(gpu.images.len(), 1, "video frames should update in-place");
}

#[test]
fn gpu_backend_renders_real_pixels_and_recovers_from_real_device_loss() {
    let Some(mut gpu) = headless() else { return };
    let mut buf = CommandBuffer::new();
    buf.push(DrawCommand::Rect {
        rect: Rect::from_min_size(Vec2::new(20.0, 20.0), Vec2::new(100.0, 60.0)),
        fill: Color::rgb(255, 0, 0),
        radius: CornerRadius::same(8.0),
        stroke: Stroke::NONE,
    });
    buf.push(DrawCommand::Text {
        text: "GPU কল্পনা".into(),
        pos: Vec2::new(20.0, 120.0),
        size: 18.0,
        color: Color::WHITE,
        strong: false,
    });

    gpu.begin_frame(320, 200, Color::BLACK);
    let stats = gpu.submit(&buf);
    assert!(stats.vertices > 8);
    assert!(gpu.end_frame().is_ok());
    let pixels = gpu.read_pixels().unwrap();
    assert_eq!(
        pixels[50 * 320 + 70],
        0xFFFF_0000,
        "rect centre must be red"
    );
    assert_eq!(
        pixels[5 * 320 + 5],
        0xFF00_0000,
        "background must be clear colour"
    );
    let text_lit = pixels[110 * 320..150 * 320]
        .iter()
        .filter(|&&p| p & 0xFF > 0)
        .count();
    assert!(text_lit > 50, "text must be drawn on the GPU");

    gpu.simulate_device_loss();
    assert!(
        gpu.end_frame().is_err(),
        "destroyed device must fail the frame"
    );
    gpu.recover().expect("device must be recreated");
    gpu.begin_frame(320, 200, Color::BLACK);
    gpu.submit(&buf);
    assert!(gpu.end_frame().is_ok());
    assert_eq!(gpu.read_pixels().unwrap()[50 * 320 + 70], 0xFFFF_0000);
}

#[test]
fn disjoint_nested_clip_skips_geometry_and_restores_parent() {
    let Some(mut gpu) = headless() else { return };
    let rect = |x, y, w, h| Rect::from_min_size(Vec2::new(x, y), Vec2::new(w, h));
    let mut buf = CommandBuffer::new();
    let red = DrawCommand::Rect {
        rect: rect(0.0, 0.0, 320.0, 200.0),
        fill: Color::rgb(255, 0, 0),
        radius: CornerRadius::ZERO,
        stroke: Stroke::NONE,
    };
    buf.push(DrawCommand::ClipPush {
        rect: rect(0.0, 0.0, 20.0, 20.0),
    });
    buf.push(DrawCommand::ClipPush {
        rect: rect(40.0, 40.0, 20.0, 20.0),
    });
    buf.push(red.clone());
    buf.push(DrawCommand::ClipPop);
    buf.push(red);
    buf.push(DrawCommand::ClipPop);
    gpu.begin_frame(320, 200, Color::BLACK);
    let stats = gpu.submit(&buf);
    assert_eq!(stats.vertices, 4);
    gpu.end_frame().unwrap();
    let pixels = gpu.read_pixels().unwrap();
    assert_eq!(pixels[10 * 320 + 10], 0xFFFF0000);
    assert_eq!(pixels[30 * 320 + 30], 0xFF000000);
    assert_eq!(pixels[50 * 320 + 50], 0xFF000000);
}

#[test]
fn resource_budget_rejects_overflow_preserves_images_and_trims_geometry() {
    let Some(mut gpu) = headless() else { return };
    let mut budget = GpuResourceBudget::ai_shared();
    budget.max_owned_image_bytes = Some(64);
    gpu.set_resource_budget(budget).unwrap();
    gpu.upload_rgba8_image(1, 2, 2, &[255; 16]).unwrap();
    gpu.upload_rgba8_image(1, 2, 2, &[128; 16]).unwrap();
    assert_eq!(gpu.resource_stats().owned_image_bytes, 16);
    gpu.upload_rgba8_image(2, 3, 4, &[255; 48]).unwrap();
    assert_eq!(gpu.resource_stats().owned_image_bytes, 64);
    assert!(gpu.upload_rgba8_image(1, 3, 3, &[255; 36]).is_err());
    assert_eq!(gpu.images.get(&1).unwrap().size, (2, 2));
    assert_eq!(gpu.resource_stats().owned_image_bytes, 64);
    gpu.remove_image(2);
    gpu.upload_rgba8_image(1, 3, 3, &[255; 36]).unwrap();
    assert_eq!(gpu.resource_stats().owned_image_bytes, 36);
    gpu.trim_transient_resources();
    assert_eq!(gpu.resource_stats().owned_image_bytes, 36);
    assert_eq!(
        gpu.resource_stats().vertex_buffer_bytes,
        INITIAL_VERTEX_BYTES
    );
    assert_eq!(gpu.resource_stats().index_buffer_bytes, INITIAL_INDEX_BYTES);
    assert_eq!(gpu.resource_stats().backdrop_bytes, 0);
    assert_eq!(gpu.resource_stats().atlas_bytes, 4 * 1024 * 1024);
}

#[test]
fn disabled_backdrop_falls_back_without_allocating_blur_chain() {
    let Some(mut gpu) = headless() else { return };
    gpu.set_resource_budget(GpuResourceBudget::ai_shared())
        .unwrap();
    let mut buf = CommandBuffer::new();
    buf.push(DrawCommand::Backdrop {
        rect: Rect::from_min_size(Vec2::ZERO, Vec2::new(100.0, 100.0)),
        radius: CornerRadius::ZERO,
        tint: Color::WHITE,
    });
    gpu.begin_frame(320, 200, Color::BLACK);
    gpu.submit(&buf);
    assert!(gpu
        .batches
        .iter()
        .all(|b| b.texture_id != Some(BACKDROP_TEXTURE)));
    gpu.end_frame().unwrap();
    assert_eq!(gpu.resource_stats().backdrop_bytes, 0);
}

#[test]
fn cache_eviction_preserves_pinned_and_uses_recent_access() {
    let Some(mut gpu) = headless() else { return };
    let mut budget = GpuResourceBudget::ai_shared();
    budget.max_owned_image_bytes = Some(64);
    gpu.set_resource_budget(budget).unwrap();
    gpu.upload_rgba8_image(1, 2, 2, &[255; 16]).unwrap();
    gpu.upload_cached_rgba8_image(2, 2, 2, &[255; 16], ImageResidency::Thumbnail)
        .unwrap();
    gpu.upload_cached_rgba8_image(3, 2, 2, &[255; 16], ImageResidency::Thumbnail)
        .unwrap();
    gpu.upload_cached_rgba8_image(4, 2, 2, &[255; 16], ImageResidency::Preview)
        .unwrap();
    let mut cmd = CommandBuffer::new();
    cmd.push(DrawCommand::Image {
        rect: Rect::from_min_size(Vec2::ZERO, Vec2::new(50.0, 50.0)),
        texture_id: 2,
        uv_rect: Rect::from_min_size(Vec2::ZERO, Vec2::new(1.0, 1.0)),
        tint: Color::WHITE,
    });
    gpu.begin_frame(320, 200, Color::BLACK);
    gpu.submit(&cmd);
    gpu.end_frame().unwrap();
    gpu.upload_cached_rgba8_image(5, 2, 2, &[255; 16], ImageResidency::Thumbnail)
        .unwrap();
    assert!(gpu.contains_image(1) && gpu.contains_image(2) && gpu.contains_image(4));
    assert!(!gpu.contains_image(3));
    assert_eq!(gpu.resource_stats().cache_evictions, 1);
    assert_eq!(gpu.resource_stats().cached_image_bytes, 48);
    assert!(gpu
        .upload_cached_rgba8_image(6, 4, 4, &[255; 64], ImageResidency::Thumbnail)
        .is_err());
    assert!(gpu.contains_image(2) && gpu.contains_image(5));
    assert_eq!(gpu.resource_stats().cache_evictions, 1);
    let mut policy = AdaptiveProfile::new(RenderingProfile::Balanced);
    assert_eq!(
        gpu.observe_resource_pressure(&mut policy, ResourcePressure::ComputeReserved)
            .unwrap(),
        RenderingProfile::AiShared
    );
    assert_eq!(
        gpu.observe_resource_pressure(&mut policy, ResourcePressure::Normal)
            .unwrap(),
        RenderingProfile::AiShared
    );
    assert_eq!(
        gpu.observe_resource_pressure(&mut policy, ResourcePressure::Normal)
            .unwrap(),
        RenderingProfile::AiShared
    );
    assert_eq!(
        gpu.observe_resource_pressure(&mut policy, ResourcePressure::Normal)
            .unwrap(),
        RenderingProfile::Balanced
    );
}

#[test]
fn arena_text_gpu_pixel_parity() {
    let Some(mut gpu) = headless() else {
        return;
    };
    let mut expected = CommandBuffer::new();
    let mut arena = CommandBuffer::new();
    arena.set_text_arena(true);
    for buffer in [&mut expected, &mut arena] {
        buffer.push_text(
            "Kathamo বাংলা",
            Vec2::new(10.0, 10.0),
            24.0,
            Color::WHITE,
            false,
        );
        buffer.push(DrawCommand::ClipPush {
            rect: Rect::from_min_size(Vec2::ZERO, Vec2::new(110.0, 90.0)),
        });
        buffer.push_text("Clipped", Vec2::new(90.0, 48.0), 16.0, Color::WHITE, true);
        buffer.push(DrawCommand::ClipPop);
        buffer.push_styled_text(
            "Styled বাংলা",
            Vec2::new(10., 80.),
            20.,
            Color::WHITE,
            Face::Bold,
            0.6,
        );
    }
    gpu.begin_frame(320, 200, Color::BLACK);
    gpu.submit(&expected);
    gpu.end_frame().unwrap();
    let pixels = gpu.read_pixels().unwrap();
    gpu.begin_frame(320, 200, Color::BLACK);
    gpu.submit(&arena);
    gpu.end_frame().unwrap();
    assert_eq!(pixels, gpu.read_pixels().unwrap());
}

#[cfg(feature = "vector-mesh")]
#[test]
fn gpu_vector_mesh_and_affine_texture_contract() {
    let Some(mut gpu) = headless() else {
        return;
    };
    let path = crate::VectorPath::from_svg_path(
        "M0 0 H30 V30 H0 Z M10 10 H20 V20 H10 Z",
        crate::FillRule::EvenOdd,
    )
    .unwrap();
    let mesh = crate::VectorMesh::prepare(&path, 0.1).unwrap();
    let t = crate::VectorTransform::translate((60., 10.))
        * crate::VectorTransform::rotate(std::f64::consts::FRAC_PI_2);
    let image = [0u8, 255, 0, 255];
    gpu.upload_rgba8_image(91, 1, 1, &image).unwrap();
    let mut cmd = CommandBuffer::new();
    cmd.push(DrawCommand::VectorMesh {
        mesh,
        transform: t,
        color: Color::rgb(255, 0, 0),
    });
    let pose = crate::VectorTransform::translate((140., 20.))
        * crate::VectorTransform::rotate(std::f64::consts::FRAC_PI_2);
    cmd.push(DrawCommand::AffineImage {
        quad: crate::AffineImage::new(Rect::from_min_size(Vec2::ZERO, Vec2::new(30., 20.)), pose)
            .unwrap(),
        texture_id: 91,
        uv_rect: Rect::from_min_size(Vec2::ZERO, Vec2::splat(1.)),
        tint: Color::WHITE,
    });
    gpu.begin_frame(320, 200, Color::BLACK);
    gpu.submit(&cmd);
    gpu.end_frame().unwrap();
    let pixels = gpu.read_pixels().unwrap();
    assert_eq!(pixels[15 * 320 + 55] & 0x00ffffff, 0x00ff0000);
    assert_eq!(pixels[25 * 320 + 45] & 0x00ffffff, 0);
    assert_eq!(pixels[35 * 320 + 130] & 0x00ffffff, 0x0000ff00);
    assert_eq!(pixels[10 * 320 + 130] & 0x00ffffff, 0);
}

#[cfg(feature = "vector-mesh")]
#[test]
fn gpu_mesh_gradient_msaa_and_budget_contract() {
    use crate::{
        FillRule, GradientSpread, MeshGradient, VectorMesh, VectorPaint, VectorPath, VectorStop,
        VectorTransform,
    };
    let Some(mut gpu) = headless() else {
        return;
    };
    gpu.set_resource_budget(GpuResourceBudget::ai_shared())
        .unwrap();
    let rect = VectorPath::from_svg_path("M0 0 H100 V60 H0 Z", FillRule::NonZero).unwrap();
    let mesh = VectorMesh::prepare(&rect, 0.1).unwrap();
    let triangle =
        VectorPath::from_svg_path("M0.25 0.25 L80.25 30.25 L0.25 60.25 Z", FillRule::NonZero)
            .unwrap();
    let tri = VectorMesh::prepare(&triangle, 0.1).unwrap();
    let stops: Arc<[VectorStop]> = Arc::from([
        VectorStop {
            offset: 0.,
            color: Color::rgb(255, 0, 0),
        },
        VectorStop {
            offset: 0.5,
            color: Color::rgb(0, 255, 0),
        },
        VectorStop {
            offset: 1.,
            color: Color::rgb(0, 0, 255),
        },
    ]);
    let linear = MeshGradient::new(&VectorPaint::Linear {
        start: Vec2::ZERO,
        end: Vec2::new(100., 0.),
        stops: stops.clone(),
        spread: GradientSpread::Pad,
    })
    .unwrap();
    let radial = MeshGradient::new(&VectorPaint::Radial {
        center: Vec2::new(50., 30.),
        radius: 30.,
        stops,
        spread: GradientSpread::Pad,
    })
    .unwrap();
    let mut cmd = CommandBuffer::new();
    cmd.push(DrawCommand::GradientMesh {
        mesh: mesh.clone(),
        transform: VectorTransform::translate((10., 10.)),
        gradient: linear,
    });
    cmd.push(DrawCommand::GradientMesh {
        mesh,
        transform: VectorTransform::translate((120., 10.)),
        gradient: radial,
    });
    cmd.push(DrawCommand::VectorMesh {
        mesh: tri,
        transform: VectorTransform::translate((10., 90.)),
        color: Color::WHITE,
    });
    let render = |gpu: &mut GpuBackend| {
        gpu.begin_frame(320, 200, Color::BLACK);
        gpu.submit(&cmd);
        gpu.end_frame().unwrap()
    };
    render(&mut gpu);
    let plain = gpu.read_pixels().unwrap();
    assert!((plain[40 * 320 + 15] >> 16) & 255 > 220);
    assert!((plain[40 * 320 + 60] >> 8) & 255 > 240);
    assert!(plain[40 * 320 + 105] & 255 > 220);
    assert!((plain[40 * 320 + 170] >> 16) & 255 > 220);
    assert!(plain[40 * 320 + 205] & 255 > 240);
    let partial = |p: &[u32]| {
        p[90 * 320..160 * 320]
            .iter()
            .filter(|&&c| c & 0xffffff != 0 && c & 0xffffff != 0xffffff)
            .count()
    };
    assert_eq!(partial(&plain), 0);
    gpu.set_mesh_msaa_budget(320 * 200 * 16).unwrap();
    render(&mut gpu);
    let aa = gpu.read_pixels().unwrap();
    assert!(
        partial(&aa) > 20,
        "MSAA must generate real fractional edge coverage"
    );
    assert_eq!(gpu.mesh_msaa_bytes(), 320 * 200 * 16);
    let stats = gpu.resource_stats();
    assert_eq!(stats.owned_image_bytes, 0);
    assert_eq!(stats.offscreen_bytes, 320 * 200 * 20);
    // Budget fallback and release, not an unbounded surface allocation.
    gpu.begin_frame(321, 200, Color::BLACK);
    gpu.submit(&cmd);
    gpu.end_frame().unwrap();
    assert_eq!(gpu.mesh_msaa_bytes(), 0);
    gpu.set_mesh_msaa_budget(0).unwrap();
    render(&mut gpu);
    assert_eq!(gpu.read_pixels().unwrap(), plain);
    let mut timings = [0u64; 30];
    for t in &mut timings {
        *t = render(&mut gpu).frame_time_us;
    }
    timings.sort_unstable();
    let plain_p50 = timings[15];
    let plain_p95 = timings[28];
    gpu.set_mesh_msaa_budget(320 * 200 * 16).unwrap();
    render(&mut gpu);
    for t in &mut timings {
        *t = render(&mut gpu).frame_time_us;
    }
    timings.sort_unstable();
    eprintln!("320x200 3 meshes, 30 frames each, headless synchronized: single p50={}us p95={}us; 4x p50={}us p95={}us; extra attachment={} bytes, renderer-owned estimate={} bytes",plain_p50,plain_p95,timings[15],timings[28],gpu.mesh_msaa_bytes(),gpu.resource_stats().estimated_owned_bytes());
}
