//! Consumer-level deterministic event-driven motion and vector path rendering.
use kathamo::prelude::*;

struct Sample {
    icon: VectorAsset,
    path: MotionPath,
    motion: Transition,
    now: f64,
    expanded: bool,
}
impl KathamoApp for Sample {
    fn default_size(&self) -> (u32, u32) {
        (80, 80)
    }
    fn handle_mouse_down(
        &mut self,
        pos: Vec2,
        _button: PointerButton,
        _ctx: &mut AppContext,
    ) -> bool {
        if !Rect::from_min_size(Vec2::ZERO, Vec2::splat(12.)).contains(pos) {
            return false;
        }
        self.expanded = !self.expanded;
        self.motion.retarget(
            if self.expanded { 1. } else { 0. },
            self.now,
            1.,
            Ease::Linear,
            false,
        )
    }
    fn update(&mut self, ctx: &mut AppContext) {
        ctx.cmd_buf.push(DrawCommand::Rect {
            rect: ctx.viewport,
            fill: Color::BLACK,
            radius: CornerRadius::ZERO,
            stroke: Stroke::NONE,
        });
        ctx.set_vector_asset(1, &mut self.icon, 8, 8).unwrap();
        let path_pose = self
            .path
            .sample(self.motion.sample(self.now, false).value as f64)
            .unwrap();
        let pose = TransformPose {
            translation: path_pose.position,
            rotation: path_pose.rotation,
            ..Default::default()
        };
        let quad = AffineImage::new(
            Rect::from_min_size(Vec2::splat(-4.), Vec2::splat(8.)),
            pose_transform(pose, Vec2::ZERO),
        )
        .unwrap();
        ctx.cmd_buf.push(DrawCommand::AffineImage {
            quad,
            texture_id: 1,
            uv_rect: Rect::from_min_size(Vec2::ZERO, Vec2::splat(1.)),
            tint: Color::WHITE,
        });
    }
}
#[test]
fn click_to_move_and_reverse_without_reupload() {
    let icon=VectorAsset::parse(r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#00ff00"/></svg>"##).unwrap();
    let source = VectorPath::from_svg_path("M20 20 H60 V60", FillRule::NonZero).unwrap();
    let mut r = HeadlessAppRunner::new(Sample {
        icon,
        path: MotionPath::prepare(&source, 0.1).unwrap(),
        motion: Transition::new(0.),
        now: 0.,
        expanded: false,
    });
    r.step_frame();
    let a = r.capture_pixels().unwrap();
    let version = r.ctx.images[&1].version;
    assert_eq!(a[20 * 80 + 20] & 0xffffff, 0x00ff00);
    assert!(r.click_at(Vec2::new(5., 5.), PointerButton::Primary));
    r.app.now = 0.5;
    r.step_frame();
    let b = r.capture_pixels().unwrap();
    assert_eq!(b[20 * 80 + 60] & 0xffffff, 0x00ff00);
    assert!(r.click_at(Vec2::new(5., 5.), PointerButton::Primary));
    assert_eq!(r.capture_pixels().unwrap(), b);
    r.app.now = 1.5;
    r.step_frame();
    assert_eq!(r.capture_pixels().unwrap(), a);
    assert_eq!(r.ctx.images[&1].version, version);
}
