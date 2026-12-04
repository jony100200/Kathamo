# Build your first Kathamo application

Kathamo provides native windows, interface controls, layouts, themes and editor workspaces. Your application supplies its own data, actions and processing.

## 1. Install and run

Install [Rust](https://rustup.rs/) and [Git](https://git-scm.com/downloads). On Windows, install the MSVC Rust toolchain and the C++ build tools requested by the Rust installer.

```bash
cargo new kathamo-hello
cd kathamo-hello
cargo add kathamo --git https://github.com/jony100200/Kathamo --tag v0.1.0-preview.2
```

Replace `src/main.rs` with:

```rust
use kathamo::prelude::*;

#[derive(Default)]
struct Hello {
    enabled: bool,
}

impl KathamoApp for Hello {
    fn title(&self) -> &str {
        "Hello, Kathamo"
    }

    fn update(&mut self, ctx: &mut AppContext) {
        let area = Rect::from_min_size(Vec2::new(40.0, 40.0), Vec2::new(320.0, 200.0));
        let mut ui = LayoutBuilder::new(area, &mut ctx.cmd_buf, &ctx.pointer, &ctx.theme);
        ui.card(|ui| {
            ui.heading("Hello, Kathamo");
            ui.label("Your first native Rust interface.");
            ui.toggle("Enable feature", &mut self.enabled);
            if ui.button("Click me") {
                println!("Clicked");
            }
        });
    }
}

fn main() {
    run_native(Hello::default()).unwrap();
}
```

Run `cargo run`. You should see a native window with a card, toggle and button. Your Rust application owns the toggle state and handles the button action.

The command selects a tagged preview rather than the moving development branch. Keep your application's `Cargo.lock` under version control and update intentionally when a new version is available.

## 2. Choose a starting point

Clone the [repository](https://github.com/jony100200/Kathamo) and run examples from its root. You can reuse their layouts and controls.

| I want to build… | Start with |
| --- | --- |
| A painting or image editor | [Creative 2D](../examples/creative_2d.rs) |
| A game or 3D editor | [Kathamo Forge](../examples/kathamo_forge.rs), [Spatial 3D](../examples/spatial_3d.rs) |
| A node-based workflow tool | [Procedural Editor](../examples/procedural_editor.rs) |
| An animation or video interface | [Video Editor](../examples/video_editor.rs) |
| An AI chat application | [Kathamo Chat](../examples/kathamo_chat/) |
| A scientific dashboard | [Scientific Workstation](../examples/scientific_workstation.rs) |
| A general desktop application | [Desktop App](../examples/desktop_app.rs) |
| A custom interface designed visually | [Visual Designer](../examples/visual_designer.rs) |

See the [example gallery](../examples/README.md) for exact run commands. The examples demonstrate UI, and some use sample data. Connect your own painting, rendering, AI or media backend to turn them into applications.

## 3. Design your interface visually

From the repository root:

```bash
cargo run --release -p kathamo --example visual_designer
```

Choose an empty layout or a starter workspace. Add components from the palette, move and resize them, and edit properties in the inspector. Use Preview to interact with supported controls.

- Save and open layouts as `.kui` documents.
- Assign state keys and action IDs so controls can connect to your application.
- Export Rust to generate an editable interface definition.
- Handle application actions and data in your own Rust code.

The designer exports interface layouts, not a complete application's business logic.

## 4. Connect your application

| Task | How |
| --- | --- |
| Add buttons, forms and panels | Compose controls with `LayoutBuilder` or `KathamoUi`. |
| Build an editor workspace | Use `WorkspaceHost` and register your editor panels. |
| Save a user's workspace | Use `save_layouts_to` and `load_layouts_from`. |
| Display an image or rendered preview | Supply pixels through `AppContext::set_image_rgba8`; advanced applications can register a compatible external GPU texture. |
| Keep long tasks off the interface thread | Run processing in your application workers and expose progress with `TaskController` or app-owned messages. |
| Customize resource use | Select a rendering profile or supply GPU resource budgets; application compute is managed separately. |

For API details and examples, use the [developer reference](../AGENT_GUIDE.md). For automated interface design and inspection, see [agent skills](../skills/README.md).

## 5. Optional vector and motion features

The default SDK includes full-color SVG assets, vector paths, cached paint, keyframe tracks, motion sequences, scientific charts and interactive vector/keyframe controls. Enable `aivn` for optional procedural presentation effects and `vector-mesh` for direct mesh rendering. Applications own their documents and history; use the existing examples and public SDK types to integrate these controls.

```bash
cargo add kathamo --git https://github.com/jony100200/Kathamo --tag v0.1.0-preview.2 --features aivn,vector-mesh
```

Direct mesh gradients support two to four stops; the cached paint path supports larger gradients. GPU multisampling is optional and budgeted. See [What's new](../CHANGELOG.md) for current capabilities and limitations.

## 6. Platform support and troubleshooting

- **Windows:** the currently qualified desktop platform. The default renderer prefers a low-power adapter and can fall back to CPU rendering when compatible GPU initialization fails.
- **Linux:** library and headless GPU rendering tests passed with NVIDIA Vulkan. Native window interaction remains unqualified.
- **Android:** the [Android demo](../examples/android_demo/) has been exercised on an emulator. Build with `pwsh tools/android/build_apk.ps1` after installing the required Android tooling. Real-device support is not yet qualified.
- **Other desktop targets:** do not assume support without testing on your target platform.

If Cargo cannot build a native dependency, check the Rust toolchain and platform build tools. If rendering fails, check graphics drivers and try the included demo before adding your application code.

For an application that needs a specific GPU, use `KATHAMO_GPU_ADAPTER` with a unique adapter-name substring. Set `WGPU_BACKEND` as appropriate for the platform. See the [developer reference](../AGENT_GUIDE.md) for advanced GPU configuration.

Report issues with the command, framework revision, operating system and a small reproduction at [GitHub Issues](https://github.com/jony100200/Kathamo/issues).

[Back to Kathamo](../README.md) · [Examples](../examples/README.md) · [What's next](../ROADMAP.md)
