# What's new

## v0.1.0-preview.2 — The Visual Motion Update

Bring your native Rust interfaces to life, from creative workspaces to AI dashboards.

- **Rich vector graphics:** full-color SVG assets, editable Bézier paths, fills, strokes, gradients, clipping and transformed hit testing.
- **Motion and animation:** reusable keyframe tracks, motion paths, sequences, interruptible transitions, animated disclosure panels and progress indicators.
- **Expressive typography:** animated text reveals that preserve complete Unicode character clusters, including Bengali and combining characters.
- **Scientific workspaces:** line charts, benchmark bars, virtualized data tables, validation summaries, responsive regions and presentation density.
- **Interactive authoring controls:** edit vector handles and keyframes, scrub a timeline, and return reversible edits to your application's history.
- **Optional visual storytelling:** enable `aivn` for procedural presentation effects, or `vector-mesh` for direct mesh rendering with two-to-four-stop gradients and optional memory-budgeted 4× GPU multisampling.
- **A lighter runtime:** smaller retained widget storage, shared vector data, reusable text buffers and less repeated rendering preparation.

### Get started

```bash
cargo add kathamo --git https://github.com/jony100200/Kathamo --tag v0.1.0-preview.2
```

Enable optional capabilities with `--features aivn,vector-mesh`. Try the new scientific workstation example from the repository root:

```bash
cargo run --release -p kathamo --example scientific_workstation
```

Kathamo provides interface and rendering components; your application provides its own data, tasks and processing engine. The example uses demonstration data.

### Compatibility

Windows native-window operation, Intel Arc Pro B60 (DirectX 12) and NVIDIA RTX 4060 Ti (Vulkan on Linux) have been tested. Linux library and headless rendering tests passed; native Linux window interaction and Android real-device support remain unqualified. CPU fallback is available; mesh antialiasing is currently GPU-only. Use the cached vector paint path for gradients with more than four stops. Full visual animation authoring inside Designer is a future update.

[Getting started](docs/GETTING_STARTED.md) · [Examples](examples/README.md) · [What's next](ROADMAP.md)

---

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
