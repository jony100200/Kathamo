//! Public SDK timeline editing + deterministic animation contract.
use kathamo::prelude::*;

struct Sample {
    keys: Vec<AuthorKey>,
    editor: KeyframeEditor,
    scratch: Vec<MotionKey>,
    playhead: u32,
    last: Option<KeyframeEdit>,
}
fn geo() -> TimelineGeometry {
    TimelineGeometry::new(
        Rect::from_min_size(Vec2::ZERO, Vec2::new(400., 110.)),
        TimelineView::new(100.),
    )
}
impl KathamoApp for Sample {
    fn default_size(&self) -> (u32, u32) {
        (400, 180)
    }
    fn update(&mut self, ctx: &mut AppContext) {
        let g = geo();
        ctx.cmd_buf.push(DrawCommand::Rect {
            rect: g.bounds,
            fill: ctx.theme.surface,
            radius: CornerRadius::ZERO,
            stroke: Stroke::NONE,
        });
        self.editor
            .render(&mut ctx.cmd_buf, &self.keys, &g, 0, &ctx.theme);
        let t = compile_author_keys(
            &self.keys,
            FrameRate::new(30, 1).unwrap(),
            &mut self.scratch,
        )
        .unwrap();
        let value = t.sample(self.playhead as f64 / 30.).unwrap();
        ctx.cmd_buf.push(DrawCommand::Rect {
            rect: Rect::from_min_size(Vec2::new(value, 130.), Vec2::splat(20.)),
            fill: Color::rgb(255, 0, 0),
            radius: CornerRadius::ZERO,
            stroke: Stroke::NONE,
        });
    }
    fn handle_mouse_down(
        &mut self,
        pos: Vec2,
        button: PointerButton,
        _ctx: &mut AppContext,
    ) -> bool {
        if button != PointerButton::Primary {
            return false;
        }
        if pos.y < 30. {
            if let Some(f) = KeyframeEditor::scrub(&geo(), pos, 100) {
                self.playhead = f;
                return true;
            }
        }
        self.editor.pointer_down(&self.keys, geo(), 0, pos, button)
    }
    fn handle_mouse_move(&mut self, pos: Vec2, _delta: Vec2, _ctx: &mut AppContext) -> bool {
        self.editor.pointer_move(&mut self.keys, pos, 100)
    }
    fn handle_mouse_up(
        &mut self,
        _pos: Vec2,
        button: PointerButton,
        _ctx: &mut AppContext,
    ) -> bool {
        if let Some(e) = self.editor.pointer_up(&self.keys, button) {
            self.last = Some(e);
            true
        } else {
            false
        }
    }
}
#[test]
fn timeline_edit_changes_rendered_playback_and_is_reversible() {
    let mut r = HeadlessAppRunner::new(Sample {
        keys: vec![
            AuthorKey {
                frame: 0,
                value: 20.,
                ease: Ease::Linear,
            },
            AuthorKey {
                frame: 50,
                value: 120.,
                ease: Ease::Linear,
            },
            AuthorKey {
                frame: 100,
                value: 220.,
                ease: Ease::Linear,
            },
        ],
        editor: KeyframeEditor::default(),
        scratch: Vec::new(),
        playhead: 50,
        last: None,
    });
    r.step_frame();
    let g = geo();
    let pos = Vec2::new(g.frame_x(50.), g.row(0).unwrap().center().y);
    assert!(r
        .app
        .handle_mouse_down(pos, PointerButton::Primary, &mut r.ctx));
    r.step_frame();
    let before = r.capture_pixels().unwrap();
    assert_eq!(before[140 * 400 + 130] & 0xffffff, 0xff0000);
    let end = Vec2::new(g.frame_x(75.), pos.y);
    assert!(r.app.handle_mouse_move(end, end - pos, &mut r.ctx));
    assert!(r
        .app
        .handle_mouse_up(end, PointerButton::Primary, &mut r.ctx));
    assert_eq!(r.app.keys[1].frame, 75);
    r.step_frame();
    let after = r.capture_pixels().unwrap();
    assert_ne!(before, after);
    assert_eq!(after[140 * 400 + 95] & 0xffffff, 0xff0000);
    assert!(r.app.last.unwrap().undo(&mut r.app.keys));
    r.step_frame();
    assert_eq!(before, r.capture_pixels().unwrap());
    assert!(r.app.last.unwrap().redo(&mut r.app.keys));
    r.step_frame();
    assert_eq!(after, r.capture_pixels().unwrap());
    assert!(r.click_at(Vec2::new(g.frame_x(75.), 15.), PointerButton::Primary));
    assert_eq!(r.app.playhead, 75);
    assert_eq!(
        r.capture_pixels().unwrap()[140 * 400 + 130] & 0xffffff,
        0xff0000
    );
}
#[cfg(feature = "vector-mesh")]
#[test]
fn gradient_mesh_cpu_fallback_renders_real_colors() {
    use std::sync::Arc;
    struct GradientApp {
        mesh: VectorMesh,
        gradient: MeshGradient,
    }
    impl KathamoApp for GradientApp {
        fn default_size(&self) -> (u32, u32) {
            (100, 60)
        }
        fn update(&mut self, ctx: &mut AppContext) {
            ctx.cmd_buf.push(DrawCommand::GradientMesh {
                mesh: self.mesh.clone(),
                transform: VectorTransform::IDENTITY,
                gradient: self.gradient.clone(),
            });
        }
    }
    let path = VectorPath::from_svg_path("M0 0 H100 V60 H0 Z", FillRule::NonZero).unwrap();
    let gradient = MeshGradient::new(&VectorPaint::Linear {
        start: Vec2::ZERO,
        end: Vec2::new(100., 0.),
        stops: Arc::from([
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
        ]),
        spread: GradientSpread::Pad,
    })
    .unwrap();
    let mut r = HeadlessAppRunner::new(GradientApp {
        mesh: VectorMesh::prepare(&path, 0.1).unwrap(),
        gradient,
    });
    r.step_frame();
    let p = r.capture_pixels().unwrap();
    assert!((p[30 * 100 + 5] >> 16) & 255 > 220);
    assert!((p[30 * 100 + 50] >> 8) & 255 > 240);
    assert!(p[30 * 100 + 95] & 255 > 220);
}
