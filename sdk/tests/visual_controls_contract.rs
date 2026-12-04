//! Consumer-level qualification of P0 visual controls.
use kathamo::prelude::*;

const TEXT: &str = "Á👩‍💻🇨🇦ক্ষ";
fn header() -> Rect {
    Rect::from_min_size(Vec2::new(10., 10.), Vec2::new(180., 30.))
}
fn canvas() -> Rect {
    Rect::from_min_size(Vec2::new(10., 150.), Vec2::new(180., 100.))
}
fn view() -> VectorTransform {
    VectorTransform::translate((10., 150.))
}
struct Sample {
    disclosure: AnimatedDisclosure,
    progress: AnimatedProgress,
    text: GraphemeReveal<'static>,
    elements: Vec<VectorElement>,
    editor: VectorPathEditor,
    last: Option<PathPointEdit>,
    layout: Option<DisclosureLayout>,
}
impl Sample {
    fn new() -> Self {
        let path =
            VectorPath::from_svg_path("M20 50 C40 15 100 15 140 50", FillRule::NonZero).unwrap();
        Self {
            disclosure: AnimatedDisclosure::new(false),
            progress: AnimatedProgress::new(0.),
            text: GraphemeReveal::new(TEXT),
            elements: path.elements().to_vec(),
            editor: VectorPathEditor::default(),
            last: None,
            layout: None,
        }
    }
}
impl KathamoApp for Sample {
    fn default_size(&self) -> (u32, u32) {
        (200, 260)
    }
    fn update(&mut self, ctx: &mut AppContext) {
        let theme = ctx.theme;
        let text = &self.text;
        let progress = &mut self.progress;
        self.layout = Some(self.disclosure.render(
            &mut ctx.cmd_buf,
            header(),
            90.,
            "Details",
            false,
            true,
            true,
            &theme,
            |cmd, r, _| {
                cmd.push(DrawCommand::Rect {
                    rect: r,
                    fill: Color::rgb(20, 70, 110),
                    radius: CornerRadius::ZERO,
                    stroke: Stroke::NONE,
                });
                text.draw(
                    cmd,
                    TypeRole::Title.style(),
                    r.min + Vec2::new(6., 6.),
                    Color::WHITE,
                    MotionPose::IDENTITY,
                    0.5,
                );
                progress.render(
                    cmd,
                    Rect::from_min_size(r.min + Vec2::new(6., 50.), Vec2::new(150., 8.)),
                    0.75,
                    &theme,
                );
            },
        ));
        self.editor
            .render(&mut ctx.cmd_buf, &self.elements, view(), canvas(), &theme);
    }
    fn handle_mouse_down(
        &mut self,
        pos: Vec2,
        button: PointerButton,
        _ctx: &mut AppContext,
    ) -> bool {
        self.disclosure
            .pointer_activate(header(), pos, button, true)
            || self
                .editor
                .pointer_down(&self.elements, view(), canvas(), pos, button)
    }
    fn handle_mouse_move(&mut self, pos: Vec2, _delta: Vec2, _ctx: &mut AppContext) -> bool {
        self.editor.pointer_move(&mut self.elements, pos)
    }
    fn handle_mouse_up(
        &mut self,
        _pos: Vec2,
        button: PointerButton,
        _ctx: &mut AppContext,
    ) -> bool {
        if let Some(edit) = self.editor.pointer_up(&self.elements, button) {
            self.last = Some(edit);
            true
        } else {
            false
        }
    }
}
#[test]
fn controls_open_and_close_and_reveal_complete_clusters() {
    kathamo::core::motion::set_instant(true);
    let mut r = HeadlessAppRunner::new(Sample::new());
    r.step_frame();
    assert!(r.app.layout.unwrap().visible_content.is_none());
    let closed = r.capture_pixels().unwrap();
    assert!(r.click_at(Vec2::new(30., 25.), PointerButton::Primary));
    let layout = r.app.layout.unwrap();
    assert_eq!(layout.visible_content, layout.interactive_content);
    let opened = r.capture_pixels().unwrap();
    assert_ne!(opened, closed);
    assert_eq!(opened[115 * 200 + 180] & 0xffffff, 0x14466e);
    assert_eq!(r.app.progress.actual(), 0.75);
    assert!(r
        .ctx
        .cmd_buf
        .commands()
        .iter()
        .any(|c| matches!(c,DrawCommand::StyledText{text,..} if text=="Á👩‍💻")));
    assert!(r.click_at(Vec2::new(30., 25.), PointerButton::Primary));
    assert!(r.app.layout.unwrap().interactive_content.is_none());
    assert_eq!(r.capture_pixels().unwrap(), closed);
}
#[test]
fn vector_edit_delivers_one_delta_and_restores_pixels() {
    let mut r = HeadlessAppRunner::new(Sample::new());
    r.step_frame();
    let original = r.app.elements.clone();
    let a = Vec2::new(50., 165.);
    let b = Vec2::new(60., 190.);
    assert!(r
        .app
        .handle_mouse_down(a, PointerButton::Primary, &mut r.ctx));
    r.step_frame();
    let before = r.capture_pixels().unwrap();
    assert!(r.app.handle_mouse_move(b, b - a, &mut r.ctx));
    r.step_frame();
    let after = r.capture_pixels().unwrap();
    assert_ne!(before, after);
    assert!(r.app.handle_mouse_up(b, PointerButton::Primary, &mut r.ctx));
    let edit = r.app.last.unwrap();
    assert_eq!(edit.handle.kind, HandleKind::Control1);
    assert!(VectorPath::new(&r.app.elements, FillRule::NonZero).is_ok());
    assert!(edit.undo(&mut r.app.elements));
    assert_eq!(r.app.elements, original);
    r.step_frame();
    assert_eq!(r.capture_pixels().unwrap(), before);
    assert!(edit.redo(&mut r.app.elements));
    r.step_frame();
    assert_eq!(r.capture_pixels().unwrap(), after);
}
