<p align="center">
  <img src="assets/KathamoFramework.png" alt="Kathamo — Native Rust UI Framework" width="100%" />
</p>

<h1 align="center">Kathamo (কাঠামো)</h1>

<p align="center"><b>Build beautiful native apps. Create more. Compute less.</b></p>

<p align="center">
  <a href="#try-it">Try it</a> ·
  <a href="docs/GETTING_STARTED.md">Build an app</a> ·
  <a href="examples/">Examples</a> ·
  <a href="ROADMAP.md">What's next</a> ·
  <a href="CHANGELOG.md">What's new</a>
</p>

Kathamo is a native Rust UI framework for creative tools, AI applications and desktop software. Build professional interfaces with ready-made controls, workspaces and editors, without embedding a browser. You bring the application's functionality; Kathamo provides the interface.

<p align="center">
  <img src="assets/kathamo-glass-demo.gif" alt="Native 3D viewport with rotating geometry, lighting and live glass controls" width="800" />
</p>

<p align="center"><i>Real-time 3D rendering with native glass controls.</i><br/>
<a href="assets/glass_viewport.jpg">Full-resolution screenshot</a> · <a href="examples/glass_viewport/">Demo source</a></p>

## The Visual Motion Update

<p align="center">
  <img src="assets/kathamo-visual-motion.gif" alt="Kathamo's native vector animation, scientific dashboards, chat interfaces, node graphs, visual Designer and studio controls" width="800" />
</p>

<p align="center"><i>The Visual Motion Update — looping showcase of real SDK-rendered examples.</i><br/>
<a href="examples/README.md">Explore the examples</a> · <a href="examples/glass_viewport/">3D viewport demo</a></p>

## What can you build?

| Build | Kathamo gives you |
| --- | --- |
| Creative tools | Canvas controls, layers and property panels, color pickers, timelines and asset browsers. |
| Game and 3D editors | Dockable workspaces, scene trees, inspectors and a place to display your own 3D renderer. |
| AI applications | Chat interfaces, model lists, progress controls, previews and resource-aware rendering options. |
| Workflow editors | Interactive node graphs, connections, zoom, pan and selection. |
| Desktop applications | Forms, menus, dialogs, themes, animated controls and keyboard navigation. |

Design layouts visually, export Rust, or write your interface directly. Reuse the same components across your applications and keep your processing engine independent.

## Why use Kathamo?

- **Build faster.** Start with reusable controls and editor workspaces rather than rebuilding your interface from scratch.
- **Keep resources for your work.** Native rendering, a low-power GPU preference, optional memory budgets and idle-aware redraws help keep UI overhead under control.
- **Make it yours.** Customize themes, layouts and components; use English and Bengali text.
- **Work with coding agents.** Inspect controls, preview screens and automate UI interactions using the [agent tools](skills/).

## Try it

Install [Rust](https://rustup.rs/) and [Git](https://git-scm.com/downloads). On Windows, use the MSVC Rust toolchain and the required C++ build tools.

```bash
git clone https://github.com/jony100200/Kathamo
cd Kathamo
cargo run --release -p kathamo --example scientific_workstation
```

Explore the charts, data table and interface controls in the scientific workstation. The first build downloads and compiles dependencies.

| Try next | Command |
| --- | --- |
| 3D viewport | `cargo run --release -p kathamo --example glass_viewport` |
| Visual interface designer | `cargo run --release -p kathamo --example visual_designer` |
| Game editor workspace | `cargo run --release -p kathamo --example kathamo_forge` |
| AI chat interface | `cargo run --release -p kathamo --example kathamo_chat` |
| Creative editor workspace | `cargo run --release -p kathamo --example creative_2d -- --native` |

Browse all [14 SDK examples](examples/). These demonstrate interface capabilities; they do not include complete painting, game, video or AI engines.

## Build your own app

```bash
cargo new my-app
cd my-app
cargo add kathamo --git https://github.com/jony100200/Kathamo --tag v0.1.0-preview.2
```

Follow the [first application tutorial](docs/GETTING_STARTED.md) for complete Rust code, workspace examples, customization and troubleshooting.

**Built with Kathamo:** [Ojon](https://github.com/jony100200/Ojon) uses the framework for its optional native model workstation interface.

## What's new

**The Visual Motion Update (v0.1.0-preview.2)** adds full-color SVG, editable vector paths, keyframe and motion controls, animated typography, scientific charts and tables, and a lighter rendering runtime. [Download the source release](https://github.com/jony100200/Kathamo/releases/tag/v0.1.0-preview.2).

## What's next?

**The Creator Update — upcoming:** richer creative editing controls and workspaces. Further updates will expand the visual Designer, accessibility and platform support.

[Explore the roadmap](ROADMAP.md) · [Read what's new](CHANGELOG.md)

## Platform support

Windows native-window operation is qualified. Linux library and headless GPU tests have passed; native Linux window interaction remains unqualified. Intel Arc Pro B60 (DirectX 12) and NVIDIA RTX 4060 Ti (Vulkan on Linux) have been tested. The Android demo has run on an emulator; real-device support needs further validation. See the [getting-started guide](docs/GETTING_STARTED.md) for platform details.

## Help shape Kathamo

Share what you are building, suggest a capability or report a problem in [GitHub Issues](https://github.com/jony100200/Kathamo/issues). If Kathamo is useful to you, star the repository or share it with another developer.

[Developer reference](AGENT_GUIDE.md) · [Agent skills](skills/) · [Contribute](CONTRIBUTING.md) · [Acknowledgements](ACKNOWLEDGEMENTS.md) · [License](LICENSE)

<p align="center"><i>Made by Kalponic Studio.</i></p>
