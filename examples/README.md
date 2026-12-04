# Explore Kathamo

Choose the interface closest to the application you want to build. Run these examples from the repository root with Rust installed.

![Real native Glass Viewport demonstration](../assets/kathamo-glass-demo.gif)

## Interactive examples

| I want to build… | Example | Run |
| --- | --- | --- |
| A 3D preview with native controls | [Glass Viewport](glass_viewport/) | `cargo run --release -p kathamo --example glass_viewport` |
| A game editor | [Kathamo Forge](kathamo_forge.rs) | `cargo run --release -p kathamo --example kathamo_forge` |
| A visual interface designer | [Visual Designer](visual_designer.rs) | `cargo run --release -p kathamo --example visual_designer` |
| An AI chat interface | [Kathamo Chat](kathamo_chat/) | `cargo run --release -p kathamo --example kathamo_chat` |
| A painting workspace | [Creative 2D](creative_2d.rs) | `cargo run --release -p kathamo --example creative_2d -- --native` |
| A 3D editing workspace | [Spatial 3D](spatial_3d.rs) | `cargo run --release -p kathamo --example spatial_3d -- --native` |
| A node-based workflow editor | [Procedural Editor](procedural_editor.rs) | `cargo run --release -p kathamo --example procedural_editor -- --native` |
| A video editing workspace | [Video Editor](video_editor.rs) | `cargo run --release -p kathamo --example video_editor -- --native` |
| A scientific dashboard | [Scientific Workstation](scientific_workstation.rs) | `cargo run --release -p kathamo --example scientific_workstation` |
| A desktop tool | [Desktop App](desktop_app.rs) | `cargo run --release -p kathamo --example desktop_app -- --native` |
| A desktop launcher | [Kolpona Shell](kolpona_shell.rs) | `cargo run --release -p kathamo --example kolpona_shell -- --native` |
| A form with bound controls | [Interactive UI](interactive_ui.rs) | `cargo run --release -p kathamo --example interactive_ui -- --native` |
| A studio component library | [Studio Kit](studio_kit.rs) | `cargo run --release -p kathamo --example studio_kit -- --native` |
| A terminal interface | [Agent TUI](agent_tui.rs) | `cargo run --release -p kathamo --example agent_tui` |

These are 14 runnable SDK examples. Some use sample data and simulated application behavior; connect your own backend to create a complete editor or AI application. The first build compiles dependencies.

## What to try

- **Glass Viewport:** drag to orbit, scroll to zoom, switch lighting or toggle scene objects.
- **Visual Designer:** choose a starter layout, add controls, move or resize them, preview, save and export Rust.
- **Creative workspaces:** explore the panels, controls and layouts you can reuse in your application.

[Full-resolution viewport screenshot](../assets/glass_viewport.jpg) · [Build your first app](../docs/GETTING_STARTED.md) · [Developer reference](../AGENT_GUIDE.md) · [What's next](../ROADMAP.md)
