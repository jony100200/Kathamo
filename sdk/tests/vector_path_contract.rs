//! Public SDK contract: transformed native vector fills and input geometry.
use kathamo::prelude::*;
struct Sample {
    path: VectorPath,
}
impl KathamoApp for Sample {
    fn default_size(&self) -> (u32, u32) {
        (64, 64)
    }
    fn update(&mut self, ctx: &mut AppContext) {
        let spec = PathRasterSpec {
            width: 64,
            height: 64,
            transform: VectorTransform::translate((40.0, 5.0))
                * VectorTransform::rotate(std::f64::consts::FRAC_PI_2),
            color: Color::rgb(20, 160, 80),
        };
        ctx.set_vector_path(17, &mut self.path, spec).unwrap();
        ctx.cmd_buf.push(DrawCommand::Image {
            rect: Rect::from_min_size(Vec2::ZERO, Vec2::splat(64.0)),
            texture_id: 17,
            uv_rect: Rect::from_min_size(Vec2::ZERO, Vec2::splat(1.0)),
            tint: Color::WHITE,
        });
    }
}
#[test]
fn path_is_reusable_and_visible_in_native_cpu_frame() {
    let path =
        VectorPath::from_svg_path("M0 0 H30 V30 H0 Z M10 10 H20 V20 H10 Z", FillRule::EvenOdd)
            .unwrap();
    let mut runner = HeadlessAppRunner::new(Sample { path });
    runner.step_frame();
    let version = runner.ctx.images[&17].version;
    let pixels = runner.capture_pixels().unwrap();
    assert_eq!(pixels[10 * 64 + 35] & 0x00ffffff, 0x0014a050);
    assert_ne!(pixels[20 * 64 + 25] & 0x00ffffff, 0x0014a050);
    runner.step_frame();
    assert_eq!(runner.ctx.images[&17].version, version);
    assert_eq!(runner.capture_pixels().unwrap(), pixels);
}
