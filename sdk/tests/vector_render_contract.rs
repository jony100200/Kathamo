//! Consumer-level proof for retained strokes, painted assets and affine animation.
use kathamo::prelude::*;
use std::{sync::Arc, time::Instant};

fn painted() -> (VectorPath, VectorPaint) {
    let line = VectorPath::from_svg_path("M4 16 H28", FillRule::NonZero).unwrap();
    let outline = line
        .stroke_outline(&VectorStroke::new(8.0).with_caps(VectorCap::Butt), 0.05)
        .unwrap();
    let paint = VectorPaint::Linear {
        start: Vec2::new(4., 0.),
        end: Vec2::new(28., 0.),
        stops: Arc::from([
            VectorStop {
                offset: 0.,
                color: Color::rgb(255, 0, 0),
            },
            VectorStop {
                offset: 1.,
                color: Color::rgb(0, 0, 255),
            },
        ]),
        spread: GradientSpread::Pad,
    };
    (outline, paint)
}
struct Sample {
    path: VectorPath,
    paint: VectorPaint,
    rotated: bool,
}
impl KathamoApp for Sample {
    fn default_size(&self) -> (u32, u32) {
        (64, 64)
    }
    fn update(&mut self, ctx: &mut AppContext) {
        let spec = PathRasterSpec {
            width: 32,
            height: 32,
            transform: VectorTransform::IDENTITY,
            color: Color::WHITE,
        };
        ctx.set_painted_vector_path(23, &mut self.path, spec, &self.paint)
            .unwrap();
        let pose = if self.rotated {
            VectorTransform::translate((40., 8.))
                * VectorTransform::rotate(std::f64::consts::FRAC_PI_2)
        } else {
            VectorTransform::translate((8., 8.))
        };
        ctx.cmd_buf.push(DrawCommand::AffineImage {
            quad: AffineImage::new(Rect::from_min_size(Vec2::ZERO, Vec2::splat(32.)), pose)
                .unwrap(),
            texture_id: 23,
            uv_rect: Rect::from_min_size(Vec2::ZERO, Vec2::splat(1.)),
            tint: Color::WHITE,
        });
    }
}
#[test]
fn rotated_gradient_stroke_preserves_texture_and_input_geometry() {
    let (path, paint) = painted();
    let mut r = HeadlessAppRunner::new(Sample {
        path,
        paint,
        rotated: false,
    });
    r.step_frame();
    let version = r.ctx.images[&23].version;
    let a = r.capture_pixels().unwrap();
    assert!((a[24 * 64 + 14] >> 16) & 255 > 200);
    r.app.rotated = true;
    r.step_frame();
    let b = r.capture_pixels().unwrap();
    assert_ne!(a, b);
    assert_eq!(r.ctx.images[&23].version, version);
    let pose = VectorTransform::translate((40., 8.))
        * VectorTransform::rotate(std::f64::consts::FRAC_PI_2);
    assert!(r.app.path.hit_test(Vec2::new(24.5, 14.5), pose));
    assert!((b[14 * 64 + 24] >> 16) & 255 > 200);
    assert!(b[33 * 64 + 24] & 255 > 200);
    r.app.rotated = false;
    r.step_frame();
    assert_eq!(r.capture_pixels().unwrap(), a);
    assert_eq!(r.ctx.images[&23].version, version);
}

#[test]
fn cached_pose_preparation_benchmark() {
    const N: usize = 240;
    let make = || {
        VectorPath::from_svg_path(
            "M10 10 C100 0 200 30 220 120 S120 240 10 200 Z",
            FillRule::NonZero,
        )
        .unwrap()
    };
    let spec = PathRasterSpec {
        width: 256,
        height: 256,
        transform: VectorTransform::IDENTITY,
        color: Color::rgb(0, 150, 180),
    };
    let mut path = make();
    let mut ctx = AppContext::default();
    // Warm both paths. Time only CPU raster preparation and SDK image registration,
    // not renderer submission or screen presentation.
    ctx.set_vector_path(25, &mut path, spec).unwrap();
    let start = Instant::now();
    for i in 0..N {
        ctx.set_vector_path(
            25,
            &mut path,
            PathRasterSpec {
                transform: VectorTransform::translate((i as f64 * 0.05, 0.)),
                ..spec
            },
        )
        .unwrap();
    }
    let rebuild = start.elapsed();
    ctx.set_vector_path(25, &mut path, spec).unwrap();
    let version = ctx.images[&25].version;
    let rect = Rect::from_min_size(Vec2::ZERO, Vec2::splat(256.));
    let start = Instant::now();
    for i in 0..N {
        ctx.set_vector_path(25, &mut path, spec).unwrap();
        std::hint::black_box(
            AffineImage::new(rect, VectorTransform::translate((i as f64 * 0.05, 0.))).unwrap(),
        );
    }
    let cached = start.elapsed();
    assert_eq!(ctx.images[&25].version, version);
    println!("{} poses, 256x256: rebuild+registration={:.3} ms, cached+pose={:.3} ms, payload={} bytes; preparation only, debug build",N,rebuild.as_secs_f64()*1000.,cached.as_secs_f64()*1000.,256*256*4);
}

#[cfg(feature = "vector-mesh")]
#[test]
fn mesh_cpu_fallback_preserves_hole_and_alpha() {
    struct MeshApp {
        mesh: VectorMesh,
    }
    impl KathamoApp for MeshApp {
        fn default_size(&self) -> (u32, u32) {
            (64, 64)
        }
        fn update(&mut self, ctx: &mut AppContext) {
            ctx.cmd_buf.push(DrawCommand::Rect {
                rect: ctx.viewport,
                fill: Color::BLACK,
                radius: CornerRadius::ZERO,
                stroke: Stroke::NONE,
            });
            ctx.cmd_buf.push(DrawCommand::VectorMesh {
                mesh: self.mesh.clone(),
                transform: VectorTransform::translate((40., 5.))
                    * VectorTransform::rotate(std::f64::consts::FRAC_PI_2),
                color: Color::rgba(255, 0, 0, 128),
            });
        }
    }
    let path =
        VectorPath::from_svg_path("M0 0 H30 V30 H0 Z M10 10 H20 V20 H10 Z", FillRule::EvenOdd)
            .unwrap();
    let mut runner = HeadlessAppRunner::new(MeshApp {
        mesh: VectorMesh::prepare(&path, 0.1).unwrap(),
    });
    runner.step_frame();
    let pixels = runner.capture_pixels().unwrap();
    assert_eq!(pixels[10 * 64 + 35] & 0x00ffffff, 0x00800000);
    assert_eq!(pixels[20 * 64 + 25] & 0x00ffffff, 0);
    // All filled samples have one source-over contribution, even shared diagonals.
    let lit = pixels.iter().filter(|&&p| p & 0x00ffffff != 0).count();
    assert_eq!(lit, 800);
    assert!(pixels
        .iter()
        .all(|&p| matches!(p & 0x00ffffff, 0 | 0x00800000)));
}
