//! Consuming-application contract: no app-specific engine or agent required.
use kathamo::prelude::*;
struct Sample {
    asset: VectorAsset,
    seconds: f64,
}
impl KathamoApp for Sample {
    fn default_size(&self) -> (u32, u32) {
        (320, 200)
    }
    fn update(&mut self, ctx: &mut AppContext) {
        let panel = Rect::from_min_size(Vec2::new(8.0, 8.0), Vec2::new(304.0, 184.0));
        let pose = MotionPreset::Slide {
            offset: Vec2::new(-30.0, 0.0),
        }
        .sample(self.seconds, 1.0, false);
        let r = animated_panel(
            &mut ctx.cmd_buf,
            panel,
            pose,
            Color::rgb(24, 33, 40),
            Color::rgb(69, 90, 92),
            8.0,
        );
        highlight_sweep(
            &mut ctx.cmd_buf,
            r,
            self.seconds as f32,
            Color::rgba(100, 190, 180, 60),
        );
        ctx.set_vector_asset(42, &mut self.asset, 64, 64).unwrap();
        ctx.cmd_buf.push(DrawCommand::Image {
            rect: Rect::from_min_size(r.min + Vec2::new(12.0, 12.0), Vec2::splat(64.0)),
            texture_id: 42,
            uv_rect: Rect::from_min_size(Vec2::ZERO, Vec2::splat(1.0)),
            tint: Color::WHITE.with_alpha((pose.opacity * 255.0) as u8),
        });
        kinetic_text(
            &mut ctx.cmd_buf,
            "Native motion",
            TypeRole::Title.style(),
            r.min + Vec2::new(90.0, 24.0),
            Color::WHITE,
            MotionPose::IDENTITY,
            self.seconds as f32,
        );
    }
}
#[test]
fn reusable_vector_animation_has_stable_upload_and_seek() {
    let asset=VectorAsset::parse(r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="red"/><rect x="32" width="32" height="64" fill="blue"/></svg>"#).unwrap();
    let mut r = HeadlessAppRunner::new(Sample {
        asset,
        seconds: 1.0,
    });
    r.step_frame();
    let version = r.ctx.images[&42].version;
    let a = r.capture_pixels().unwrap();
    let red = a[40 * 320 + 30];
    let blue = a[40 * 320 + 65];
    assert_eq!(red & 0x00ffffff, 0x00ff0000);
    assert_eq!(blue & 0x00ffffff, 0x000000ff);
    r.app.seconds = 0.5;
    r.step_frame();
    let b = r.capture_pixels().unwrap();
    assert_ne!(a, b);
    r.app.seconds = 1.0;
    r.step_frame();
    assert_eq!(r.ctx.images[&42].version, version);
    assert_eq!(r.capture_pixels().unwrap(), a);
}
