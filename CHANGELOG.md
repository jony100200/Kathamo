# What's new

## v0.1.0-preview.1 — The Performance Update

Build more responsive workspaces and keep more of your hardware available for the actual work.

- **Larger collections:** browse lists, assets, scene trees and keyframes without drawing every off-screen item.
- **More efficient editing:** reduce repeated layout and graph processing when working on complex interfaces.
- **Resource-aware rendering:** choose optional memory budgets and lighter rendering profiles for AI and creative workloads.
- **Canvas undo and redo:** use standard keyboard shortcuts to reverse and restore strokes in the built-in canvas editor.
- **Lower repeated preparation:** reuse image and text resources between frames.

### Get started

Install this preview in your Rust application:

```bash
cargo add kathamo --git https://github.com/jony100200/Kathamo --tag v0.1.0-preview.1
```

### What existing applications need to know

Resource profiles are opt-in; no separate monitoring service is required. Applications using public struct literals for `CanvasEditor` or `NodeEditor` may need to initialize new fields. Prefer constructors and defaults.

Windows is the currently qualified desktop platform. Linux and further GPU configurations remain pending. Results depend on your application and hardware.

[Getting started](docs/GETTING_STARTED.md) · [Examples](examples/README.md) · [What's next](ROADMAP.md)
