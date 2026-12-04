//! Standard Application Lifecycle, Context, and Runner for Kathamo SDK.

use std::collections::HashMap;
use std::sync::Arc;
use ui_core::*;
use ui_platform::{FocusManager, ImeEvent, Key, Modifiers, PointerButton, PointerState};
use ui_render::CommandBuffer;
use ui_render::{CpuBackend, GpuBackend, RenderBackend};
use ui_themes::ThemePalette;

/// An RGBA8 frame supplied by the consuming application (4 bytes per pixel).
pub struct ImageFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    pub version: u64,
}

/// Secondary OS-window lifecycle request, processed by NativeAppRunner.
pub enum WindowRequest {
    Open {
        id: String,
        title: String,
        width: u32,
        height: u32,
    },
    Close {
        id: String,
    },
}

/// Wakes the UI thread from any thread so it draws a new frame, for example when
/// a network reply arrives. Clone it into worker threads; `wake()` is cheap and
/// does nothing once the app has closed.
#[derive(Clone)]
pub struct UiWaker(Arc<dyn Fn() + Send + Sync>);

impl UiWaker {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(wake))
    }

    pub fn wake(&self) {
        (self.0)()
    }
}

impl std::fmt::Debug for UiWaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UiWaker")
    }
}

/// Unified runtime context provided to applications on each frame.
pub struct AppContext {
    pub window_id: String,
    pub window_requests: Vec<WindowRequest>,
    pub scale: f32,
    pub physical_size: (u32, u32),
    pub viewport: Rect,
    /// Part of the viewport not covered by system UI (phone status bar, gesture
    /// bar, display cutout). Equal to `viewport` on desktop. Lay out inside it.
    pub safe_area: Rect,
    pub pointer: PointerState,
    pub focus: FocusManager,
    pub theme: ThemePalette,
    pub cmd_buf: CommandBuffer,
    pub frame_count: u64,
    pub images: HashMap<u64, ImageFrame>,
    next_image_version: u64,
    /// Set by the platform runner: wakes the UI from other threads.
    pub(crate) waker: Option<UiWaker>,
    /// Set by the platform runner: a private, writable folder for this app.
    pub(crate) data_dir: Option<std::path::PathBuf>,
    /// The app wants text typed: phones show the on-screen keyboard while true.
    pub(crate) text_input_wanted: bool,
}

impl Default for AppContext {
    fn default() -> Self {
        Self::new(1440, 900, 1.0)
    }
}

impl AppContext {
    pub fn new(width: u32, height: u32, scale: f32) -> Self {
        let logical_w = width as f32 / scale;
        let logical_h = height as f32 / scale;
        Self {
            window_id: "main".into(),
            window_requests: Vec::new(),
            scale,
            physical_size: (width, height),
            viewport: Rect::from_min_size(Vec2::ZERO, Vec2::new(logical_w, logical_h)),
            safe_area: Rect::from_min_size(Vec2::ZERO, Vec2::new(logical_w, logical_h)),
            pointer: PointerState::default(),
            focus: FocusManager::new(),
            theme: ThemePalette::dark(),
            cmd_buf: CommandBuffer::new(),
            frame_count: 0,
            images: HashMap::new(),
            next_image_version: 0,
            waker: None,
            data_dir: None,
            text_input_wanted: false,
        }
    }

    /// Handle that redraws the UI from any thread. `None` in headless runs.
    pub fn waker(&self) -> Option<UiWaker> {
        self.waker.clone()
    }

    /// Private folder where the app may keep settings and caches. On Android it
    /// is the app's internal storage; on desktop a per-app folder under the
    /// user's data directory. `None` when the platform gives none (headless).
    pub fn data_dir(&self) -> Option<&std::path::Path> {
        self.data_dir.as_deref()
    }

    /// Ask for text entry. On a phone this shows the on-screen keyboard while
    /// `true` and hides it when `false`; typed text arrives through
    /// `KathamoApp::handle_text_input`. Desktop keyboards are always available.
    /// When the user closes the keyboard outside the app (Android's Back), the
    /// platform clears the request: check `text_input_wanted()` each frame and
    /// drop text focus when it turns false.
    pub fn set_text_input(&mut self, wanted: bool) {
        self.text_input_wanted = wanted;
    }

    pub fn text_input_wanted(&self) -> bool {
        self.text_input_wanted
    }

    /// Register or update an RGBA8 image for use with DrawCommand::Image.
    /// CPU-safe-mode and GPU rendering both consume this same image.
    pub fn set_image_rgba8(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        rgba: impl Into<Arc<[u8]>>,
    ) -> Result<(), String> {
        let rgba = rgba.into();
        if width == 0
            || height == 0
            || (width as usize)
                .checked_mul(height as usize)
                .and_then(|v| v.checked_mul(4))
                != Some(rgba.len())
        {
            return Err("invalid RGBA8 image dimensions or byte count".into());
        }
        self.next_image_version = self.next_image_version.wrapping_add(1);
        self.images.insert(
            id,
            ImageFrame {
                width,
                height,
                rgba,
                version: self.next_image_version,
            },
        );
        Ok(())
    }

    pub fn remove_image(&mut self, id: u64) {
        self.images.remove(&id);
    }

    /// Register a retained vector asset raster. The caller owns the image ID and
    /// must remove it when no longer needed. Identical cached pixels do not bump
    /// the image version or trigger another texture upload.
    pub fn set_vector_asset(
        &mut self,
        id: u64,
        asset: &mut ui_render::VectorAsset,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let frame = asset.raster(width, height).map_err(|e| e.to_string())?;
        self.set_vector_frame(id, frame)
    }

    /// Register a prepared vector path using its explicit physical pixel transform.
    pub fn set_vector_path(
        &mut self,
        id: u64,
        path: &mut ui_render::VectorPath,
        spec: ui_render::PathRasterSpec,
    ) -> Result<(), String> {
        let frame = path.raster(spec).map_err(|e| e.to_string())?;
        self.set_vector_frame(id, frame)
    }

    fn set_vector_frame(&mut self, id: u64, frame: &ui_render::VectorFrame) -> Result<(), String> {
        if self.images.get(&id).is_some_and(|image| {
            image.width == frame.width
                && image.height == frame.height
                && Arc::ptr_eq(&image.rgba, &frame.rgba)
        }) {
            return Ok(());
        }
        self.set_image_rgba8(id, frame.width, frame.height, frame.rgba.clone())
    }

    /// Register a solid or gradient-painted retained path through the same image cache.
    pub fn set_painted_vector_path(
        &mut self,
        id: u64,
        path: &mut ui_render::VectorPath,
        spec: ui_render::PathRasterSpec,
        paint: &ui_render::VectorPaint,
    ) -> Result<(), String> {
        let frame = path
            .raster_painted(spec, paint)
            .map_err(|e| e.to_string())?;
        self.set_vector_frame(id, frame)
    }

    /// Queue a secondary OS window, rendered through KathamoApp::update_window.
    pub fn open_window(&mut self, id: &str, title: &str, width: u32, height: u32) {
        if id != "main" && !id.is_empty() {
            self.window_requests.push(WindowRequest::Open {
                id: id.into(),
                title: title.into(),
                width: width.max(240),
                height: height.max(180),
            });
        }
    }

    pub fn close_window(&mut self, id: &str) {
        if id != "main" {
            self.window_requests
                .push(WindowRequest::Close { id: id.into() });
        }
    }

    /// Resize context viewport on OS window resize.
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        self.scale = scale;
        self.physical_size = (width, height);
        self.viewport = Rect::from_min_size(
            Vec2::ZERO,
            Vec2::new(width as f32 / scale, height as f32 / scale),
        );
        // The platform runner re-applies system insets after a resize.
        self.safe_area = self.viewport;
    }

    /// Logical bounding rectangle of the application window.
    pub fn bounds(&self) -> Rect {
        self.viewport
    }

    /// Logical rectangle free of system UI; same as `bounds()` on desktop.
    pub fn safe_bounds(&self) -> Rect {
        self.safe_area
    }

    /// Active theme palette reference.
    pub fn palette(&self) -> &ThemePalette {
        &self.theme
    }
}

/// The core application trait that consuming applications implement.
pub trait KathamoApp: 'static {
    /// Window title.
    fn title(&self) -> &str {
        "Kathamo Application"
    }

    /// Initial logical window dimensions.
    fn default_size(&self) -> (u32, u32) {
        (1440, 900)
    }

    /// Open the main native window maximized. Default: `false` (uses `default_size`).
    /// Useful on small or high-DPI screens where `default_size` would run off-screen.
    fn start_maximized(&self) -> bool {
        false
    }

    /// Optional initialization logic.
    fn init(&mut self, _ctx: &mut AppContext) {}

    /// Main frame update and UI command generation loop.
    fn update(&mut self, ctx: &mut AppContext);

    /// Optional pointer input hook.
    fn handle_mouse_down(
        &mut self,
        _pos: Vec2,
        _button: PointerButton,
        _ctx: &mut AppContext,
    ) -> bool {
        false
    }

    /// Pointer movement (including dragging) in logical coordinates.
    fn handle_mouse_move(&mut self, _pos: Vec2, _delta: Vec2, _ctx: &mut AppContext) -> bool {
        false
    }

    fn handle_mouse_up(
        &mut self,
        _pos: Vec2,
        _button: PointerButton,
        _ctx: &mut AppContext,
    ) -> bool {
        false
    }

    fn handle_scroll(&mut self, _delta: Vec2, _pos: Vec2, _ctx: &mut AppContext) -> bool {
        false
    }

    fn handle_key_down(&mut self, _key: Key, _modifiers: Modifiers, _ctx: &mut AppContext) -> bool {
        false
    }

    /// Key release. Default: ignored.
    fn handle_key_up(&mut self, _key: Key, _modifiers: Modifiers, _ctx: &mut AppContext) -> bool {
        false
    }

    fn handle_text_input(&mut self, _text: &str, _ctx: &mut AppContext) -> bool {
        false
    }

    fn handle_ime(&mut self, _event: ImeEvent, _ctx: &mut AppContext) -> bool {
        false
    }

    /// The OS dropped files on the window (a batch: everything dropped together). The pointer
    /// position is `ctx.pointer.position`, the last place the cursor was over the window.
    /// Return `true` when the files were taken. Default: ignored.
    fn handle_files_dropped(
        &mut self,
        _paths: Vec<std::path::PathBuf>,
        _ctx: &mut AppContext,
    ) -> bool {
        false
    }

    /// Files are being dragged over the window (not dropped yet): a hint to show a drop target.
    fn handle_files_hovered(&mut self, _paths: Vec<std::path::PathBuf>, _ctx: &mut AppContext) {}

    /// The drag left the window or was cancelled, so the drop target hint can go.
    fn handle_files_hover_cancelled(&mut self, _ctx: &mut AppContext) {}

    /// Render a secondary native window. Override to display detached editor content.
    /// The default renders the application's regular interface.
    fn update_window(&mut self, _window_id: &str, ctx: &mut AppContext) {
        self.update(ctx);
    }

    /// The default routes window-specific input to the normal app hooks.
    fn handle_window_mouse_down(
        &mut self,
        _id: &str,
        pos: Vec2,
        button: PointerButton,
        ctx: &mut AppContext,
    ) -> bool {
        self.handle_mouse_down(pos, button, ctx)
    }
    fn handle_window_mouse_move(
        &mut self,
        _id: &str,
        pos: Vec2,
        delta: Vec2,
        ctx: &mut AppContext,
    ) -> bool {
        self.handle_mouse_move(pos, delta, ctx)
    }
    fn handle_window_mouse_up(
        &mut self,
        _id: &str,
        pos: Vec2,
        button: PointerButton,
        ctx: &mut AppContext,
    ) -> bool {
        self.handle_mouse_up(pos, button, ctx)
    }
    fn handle_window_scroll(
        &mut self,
        _id: &str,
        delta: Vec2,
        pos: Vec2,
        ctx: &mut AppContext,
    ) -> bool {
        self.handle_scroll(delta, pos, ctx)
    }
    fn handle_window_key_down(
        &mut self,
        _id: &str,
        key: Key,
        modifiers: Modifiers,
        ctx: &mut AppContext,
    ) -> bool {
        self.handle_key_down(key, modifiers, ctx)
    }
    fn handle_window_key_up(
        &mut self,
        _id: &str,
        key: Key,
        modifiers: Modifiers,
        ctx: &mut AppContext,
    ) -> bool {
        self.handle_key_up(key, modifiers, ctx)
    }
    fn handle_window_text_input(&mut self, _id: &str, text: &str, ctx: &mut AppContext) -> bool {
        self.handle_text_input(text, ctx)
    }
    fn handle_window_ime(&mut self, _id: &str, event: ImeEvent, ctx: &mut AppContext) -> bool {
        self.handle_ime(event, ctx)
    }
    fn window_closed(&mut self, _id: &str) {}

    /// Prepare a secondary window's own GPU device for same-device textures.
    fn prepare_window_gpu(&mut self, _id: &str, gpu: &mut GpuBackend) {
        self.prepare_gpu(gpu);
    }

    /// Optional zero-copy GPU viewport registration and rendering hook.
    /// `GpuBackend::register_external_view` accepts same-device wgpu texture views.
    /// Applications may also read `resource_stats`, apply a rendering profile, or
    /// feed a sequenced authoritative monitor sample to `observe_resource_sample` here.
    /// A host can retain the latest sample; duplicate sequence numbers are ignored.
    /// Do not poll a monitor during rendering. Cached image
    /// uploads are disposable; check `contains_image` before reusing their IDs.
    fn prepare_gpu(&mut self, _gpu: &mut GpuBackend) {}

    /// Enable this for animation or other actively updating views.
    fn wants_continuous_redraw(&self) -> bool {
        false
    }
}

/// A file-drag event from the platform layer (winit `HoveredFile`, `HoveredFileCancelled`,
/// `DroppedFile`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDropEvent {
    Hovered(std::path::PathBuf),
    HoverCancelled,
    Dropped(std::path::PathBuf),
}

/// Collects file-drag events (the OS sends one per file) and hands each batch to the app in one
/// call, so an app sees "these files were dropped" rather than a file at a time.
#[derive(Default)]
pub struct FileDropQueue {
    hovered: Vec<std::path::PathBuf>,
    dropped: Vec<std::path::PathBuf>,
    cancelled: bool,
}

impl FileDropQueue {
    pub fn push(&mut self, event: FileDropEvent) {
        match event {
            FileDropEvent::Hovered(path) => {
                self.cancelled = false;
                self.hovered.push(path);
            }
            FileDropEvent::HoverCancelled => {
                self.hovered.clear();
                self.cancelled = true;
            }
            FileDropEvent::Dropped(path) => {
                self.hovered.clear();
                self.dropped.push(path);
            }
        }
    }

    /// True when `deliver` has something to say.
    pub fn is_pending(&self) -> bool {
        self.cancelled || !self.hovered.is_empty() || !self.dropped.is_empty()
    }

    /// Calls the app's hooks for what was queued, and empties the queue. Returns whether the
    /// app took dropped files.
    pub fn deliver<A: KathamoApp>(&mut self, app: &mut A, ctx: &mut AppContext) -> bool {
        let mut taken = false;
        if std::mem::take(&mut self.cancelled) {
            app.handle_files_hover_cancelled(ctx);
        }
        let hovered = std::mem::take(&mut self.hovered);
        if !hovered.is_empty() {
            app.handle_files_hovered(hovered, ctx);
        }
        let dropped = std::mem::take(&mut self.dropped);
        if !dropped.is_empty() {
            taken = app.handle_files_dropped(dropped, ctx);
        }
        taken
    }
}

/// Headless test runner executing frames without requiring an OS window.
pub struct HeadlessAppRunner<A: KathamoApp> {
    pub app: A,
    pub ctx: AppContext,
}

impl<A: KathamoApp> HeadlessAppRunner<A> {
    pub fn new(mut app: A) -> Self {
        let (width, height) = app.default_size();
        let mut ctx = AppContext::new(width, height, 1.0);
        app.init(&mut ctx);
        Self { app, ctx }
    }

    /// Like `new`, with a waker and a data folder, so tests can cover worker
    /// threads and saved settings the way the native runners provide them.
    pub fn with_platform(
        mut app: A,
        waker: Option<UiWaker>,
        data_dir: Option<std::path::PathBuf>,
    ) -> Self {
        let (width, height) = app.default_size();
        let mut ctx = AppContext::new(width, height, 1.0);
        ctx.waker = waker;
        ctx.data_dir = data_dir;
        app.init(&mut ctx);
        Self { app, ctx }
    }

    /// Deliver a deterministic click without an operating-system mouse.
    /// Useful for coding agents verifying UI interaction in headless mode.
    pub fn click_at(&mut self, pos: Vec2, button: PointerButton) -> bool {
        self.ctx.pointer.on_move(pos);
        self.ctx.pointer.on_button_down(button);
        let handled = self.app.handle_mouse_down(pos, button, &mut self.ctx);
        self.step_frame();
        self.app.handle_mouse_up(pos, button, &mut self.ctx);
        self.ctx.pointer.on_button_up(button);
        self.step_frame();
        handled
    }

    /// Deliver files dropped on the window, through the same queue the native runner uses.
    pub fn drop_files(&mut self, paths: &[std::path::PathBuf]) -> bool {
        let mut queue = FileDropQueue::default();
        for path in paths {
            queue.push(FileDropEvent::Dropped(path.clone()));
        }
        let taken = queue.deliver(&mut self.app, &mut self.ctx);
        self.step_frame();
        taken
    }

    /// Render actual UI pixels to an ARGB8 bitmap for deterministic visual inspection.
    /// Call step_frame() first, or call this after click_at().
    pub fn capture_pixels(&self) -> Result<Vec<u32>, String> {
        let (width, height) = self.ctx.physical_size;
        if width == 0 || height == 0 {
            return Err("empty viewport".into());
        }
        let mut cpu = CpuBackend::new();
        cpu.set_scale_factor(self.ctx.scale);
        for (id, image) in &self.ctx.images {
            cpu.upload_shared_rgba8_image(*id, image.width, image.height, image.rgba.clone())?;
        }
        cpu.begin_frame(width, height, self.ctx.theme.canvas);
        cpu.submit(&self.ctx.cmd_buf);
        cpu.end_frame()?;
        Ok(cpu.pixels().to_vec())
    }

    /// Execute a simulated frame, returning the count of emitted draw commands.
    pub fn step_frame(&mut self) -> usize {
        self.ctx.cmd_buf.clear();
        self.ctx.frame_count += 1;
        self.app.update(&mut self.ctx);
        self.ctx.pointer.step_frame();
        self.ctx.cmd_buf.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestApp {
        rendered_frames: u64,
        pointer_clicks: u64,
    }

    impl KathamoApp for TestApp {
        fn title(&self) -> &str {
            "Test Suite App"
        }

        fn default_size(&self) -> (u32, u32) {
            (1280, 720)
        }

        fn update(&mut self, ctx: &mut AppContext) {
            self.rendered_frames += 1;
            self.pointer_clicks += u64::from(ctx.pointer.primary_clicked);
            ctx.cmd_buf.push(ui_render::DrawCommand::Rect {
                rect: Rect::from_min_size(Vec2::ZERO, Vec2::new(100.0, 100.0)),
                fill: Color::WHITE,
                radius: CornerRadius::ZERO,
                stroke: Stroke::NONE,
            });
        }
    }

    #[test]
    fn test_headless_app_runner_executes_lifecycle() {
        let app = TestApp {
            rendered_frames: 0,
            pointer_clicks: 0,
        };
        let mut runner = HeadlessAppRunner::new(app);
        assert_eq!(runner.ctx.physical_size, (1280, 720));
        assert_eq!(runner.ctx.viewport.size(), Vec2::new(1280.0, 720.0));

        let command_count = runner.step_frame();
        assert_eq!(command_count, 1);
        assert_eq!(runner.app.rendered_frames, 1);
        assert_eq!(runner.ctx.frame_count, 1);
    }

    #[test]
    fn headless_pointer_edges_expire_after_each_frame() {
        let mut runner = HeadlessAppRunner::new(TestApp {
            rendered_frames: 0,
            pointer_clicks: 0,
        });
        runner.click_at(Vec2::new(10.0, 10.0), PointerButton::Primary);
        runner.step_frame();
        assert_eq!(runner.app.pointer_clicks, 1);
        assert!(!runner.ctx.pointer.primary_down);
        runner.ctx.pointer.on_button_down(PointerButton::Primary);
        runner.step_frame();
        runner.step_frame();
        assert_eq!(runner.app.pointer_clicks, 2);
        assert!(runner.ctx.pointer.primary_down);
    }

    #[derive(Default)]
    struct DropApp {
        dropped: Vec<Vec<std::path::PathBuf>>,
        hovered: Vec<Vec<std::path::PathBuf>>,
        cancels: u32,
        last_pointer: Vec2,
    }

    impl KathamoApp for DropApp {
        fn update(&mut self, _ctx: &mut AppContext) {}
        fn handle_files_dropped(
            &mut self,
            paths: Vec<std::path::PathBuf>,
            ctx: &mut AppContext,
        ) -> bool {
            self.last_pointer = ctx.pointer.position;
            self.dropped.push(paths);
            true
        }
        fn handle_files_hovered(&mut self, paths: Vec<std::path::PathBuf>, _ctx: &mut AppContext) {
            self.hovered.push(paths);
        }
        fn handle_files_hover_cancelled(&mut self, _ctx: &mut AppContext) {
            self.cancels += 1;
        }
    }

    #[test]
    fn headless_drop_reaches_the_app_hook_as_one_batch() {
        let mut runner = HeadlessAppRunner::new(DropApp::default());
        let files = [
            std::path::PathBuf::from("a.png"),
            std::path::PathBuf::from("b.png"),
        ];
        assert!(runner.drop_files(&files));
        assert_eq!(runner.app.dropped, vec![files.to_vec()]);
    }

    #[test]
    fn queue_batches_events_and_orders_hover_cancel_drop() {
        let mut ctx = AppContext::new(100, 100, 1.0);
        let mut app = DropApp::default();
        let mut queue = FileDropQueue::default();
        assert!(!queue.is_pending());
        queue.push(FileDropEvent::Hovered("x.png".into()));
        queue.push(FileDropEvent::Hovered("y.png".into()));
        assert!(!queue.deliver(&mut app, &mut ctx));
        assert_eq!(app.hovered.len(), 1);
        assert_eq!(app.hovered[0].len(), 2);
        queue.push(FileDropEvent::HoverCancelled);
        queue.deliver(&mut app, &mut ctx);
        assert_eq!(app.cancels, 1);
        // A hover followed by a drop clears the hover and delivers only the drop.
        queue.push(FileDropEvent::Hovered("z.png".into()));
        queue.push(FileDropEvent::Dropped("z.png".into()));
        assert!(queue.deliver(&mut app, &mut ctx));
        assert_eq!(app.hovered.len(), 1);
        assert_eq!(app.dropped, vec![vec![std::path::PathBuf::from("z.png")]]);
        assert!(!queue.is_pending());
    }
}
