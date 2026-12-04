//! Scientific workstation showcase. Demonstration data only; no AI or GPU compute jobs.
use kathamo::prelude::*;
use kathamo::widgets::TypeRole;

struct Showcase {
    density: UiDensity,
    table: TableView,
    interaction: TableInteraction,
    ids: [u64; 3],
    validation: FormValidation,
    configured: bool,
    accepted: bool,
    light: bool,
}
impl Default for Showcase {
    fn default() -> Self {
        let mut validation = FormValidation::default();
        validation.set("dataset", "Dataset", Some("Select a demonstration dataset"));
        Self {
            density: UiDensity::Standard,
            table: TableView::default(),
            interaction: TableInteraction::default(),
            ids: [1, 2, 3],
            validation,
            configured: false,
            accepted: false,
            light: false,
        }
    }
}
impl Showcase {
    fn areas(&self, bounds: Rect) -> (Rect, Rect, Rect) {
        let regions = workstation_regions(bounds, true, self.density);
        let r = regions.content;
        let start = r.min + Vec2::new(16.0, 100.0);
        let w = (r.width() - 32.0).max(0.0);
        let h = (r.height() - 110.0).max(0.0);
        let chart = Rect::from_min_size(start, Vec2::new(w, h * 0.38));
        let bars = Rect::from_min_size(
            Vec2::new(start.x, chart.max.y + 12.0),
            Vec2::new(w, h * 0.20),
        );
        let table = Rect::from_min_max(
            Vec2::new(start.x, bars.max.y + 12.0),
            Vec2::new(start.x + w, r.max.y - 10.0),
        );
        (chart, bars, table)
    }
    fn palette(&self) -> ThemePalette {
        let mut p = if self.light {
            ThemePalette::light()
        } else {
            ThemePalette::dark()
        };
        p.accent = if self.light {
            Color::rgb(38, 120, 109)
        } else {
            Color::rgb(105, 201, 181)
        };
        p.accent_hover = p.accent;
        p
    }
    fn button_area(&self, bounds: Rect, index: usize) -> Rect {
        let r = workstation_regions(bounds, true, self.density).content;
        let w = ((r.width() - 44.0) / 3.0).clamp(0.0, 160.0);
        Rect::from_min_size(
            r.min + Vec2::new(16.0 + index as f32 * (w + 6.0), 50.0),
            Vec2::new(w, 34.0),
        )
    }
}
impl KathamoApp for Showcase {
    fn title(&self) -> &str {
        "Kathamo — Scientific workstation"
    }
    fn default_size(&self) -> (u32, u32) {
        (1440, 900)
    }
    fn update(&mut self, ctx: &mut AppContext) {
        let p = self.palette();
        ctx.theme = p;
        let bounds = ctx.bounds();
        let r = workstation_regions(bounds, true, self.density);
        let (chart, bars, table) = self.areas(bounds);
        let title = self.density.text(TypeRole::Display);
        let body = self.density.text(TypeRole::Body);
        let surface = |cmd: &mut CommandBuffer, rect: Rect, color: Color| {
            cmd.push(DrawCommand::Rect {
                rect,
                fill: color,
                radius: CornerRadius::same(6.0),
                stroke: Stroke::NONE,
            })
        };
        surface(&mut ctx.cmd_buf, r.navigation, p.surface);
        title.draw(
            &mut ctx.cmd_buf,
            if r.compact { "K" } else { "Kathamo" },
            r.navigation.min + Vec2::new(12.0, 20.0),
            p.accent,
        );
        title.draw(
            &mut ctx.cmd_buf,
            "Scientific workstation",
            r.content.min + Vec2::new(16.0, 8.0),
            p.text,
        );
        for (i, label) in ["Choose dataset", "Validate & run", "Theme / density"]
            .iter()
            .enumerate()
        {
            let b = self.button_area(bounds, i);
            surface(&mut ctx.cmd_buf, b, p.elevated);
            let fitted =
                kathamo::render::fit_text(label, body.size, false, (b.width() - 12.0).max(0.0));
            body.draw(
                &mut ctx.cmd_buf,
                &fitted,
                b.min + Vec2::new(6.0, 9.0),
                p.text,
            );
        }
        let loss = [(0.0, 2.4), (10.0, 1.2), (25.0, 0.8), (40.0, 0.5)];
        let eval = [(0.0, 2.6), (10.0, 1.5), (25.0, 1.0), (40.0, 0.7)];
        scientific_chart(
            &mut ctx.cmd_buf,
            chart,
            &p,
            &[
                NamedSeries {
                    name: "Training",
                    series: PlotSeries {
                        points: &loss,
                        color: p.accent,
                    },
                },
                NamedSeries {
                    name: "Validation",
                    series: PlotSeries {
                        points: &eval,
                        color: p.warning,
                    },
                },
            ],
            "Step (demo)",
            "Loss",
            Some(ctx.pointer.position),
        );
        benchmark_bars(
            &mut ctx.cmd_buf,
            bars,
            &p,
            &[
                BenchmarkBar {
                    name: "Baseline",
                    value: 30.0,
                    color: p.text_muted,
                },
                BenchmarkBar {
                    name: "Candidate",
                    value: 47.0,
                    color: p.accent,
                },
            ],
            "tok/s (demo)",
        );
        self.table.row_height = self.density.row_height();
        let ids = self.ids;
        self.table.render(
            &mut ctx.cmd_buf,
            table,
            &p,
            &[
                TableColumn {
                    title: "Run",
                    weight: 2.0,
                },
                TableColumn {
                    title: "Result",
                    weight: 1.0,
                },
            ],
            ids.len(),
            |row, col| {
                if col == 0 {
                    format!("Demo experiment {}", ids[row])
                } else {
                    "Sample".into()
                }
            },
        );
        if let Some(panel) = r.inspector {
            surface(&mut ctx.cmd_buf, panel, p.surface);
            body.draw(
                &mut ctx.cmd_buf,
                "DEMONSTRATION ONLY",
                panel.min + Vec2::new(12.0, 16.0),
                p.text,
            );
            let box_rect = Rect::from_min_size(
                panel.min + Vec2::new(12.0, 50.0),
                Vec2::new((panel.width() - 24.0).max(0.0), 100.0),
            );
            self.validation
                .render_summary(&mut ctx.cmd_buf, box_rect, &p, self.density);
            if self.accepted {
                body.draw(
                    &mut ctx.cmd_buf,
                    "Validated locally",
                    panel.min + Vec2::new(12.0, 164.0),
                    p.success,
                );
            }
        } else {
            let status = if self.accepted {
                "OK"
            } else if self.configured {
                "Ready"
            } else {
                "Setup"
            };
            let status = kathamo::render::fit_text(
                status,
                body.size,
                false,
                (r.navigation.width() - 8.0).max(0.0),
            );
            body.draw(
                &mut ctx.cmd_buf,
                &status,
                r.navigation.min + Vec2::new(4.0, 80.0),
                p.text_muted,
            );
        }
    }
    fn handle_mouse_down(
        &mut self,
        pos: Vec2,
        button: PointerButton,
        ctx: &mut AppContext,
    ) -> bool {
        if button != PointerButton::Primary {
            return false;
        }
        let bounds = ctx.bounds();
        if self.button_area(bounds, 0).contains(pos) {
            self.configured = true;
            self.validation.set("dataset", "Dataset", None);
            return true;
        }
        if self.button_area(bounds, 1).contains(pos) {
            self.accepted = self.validation.can_submit();
            return true;
        }
        if self.button_area(bounds, 2).contains(pos) {
            self.light = !self.light;
            self.density = if self.light {
                UiDensity::Presentation
            } else {
                UiDensity::Standard
            };
            return true;
        }
        let (_, _, table) = self.areas(bounds);
        if self
            .interaction
            .select_at(&mut self.table, table, &self.ids, pos)
        {
            return true;
        }
        if pos.y >= table.min.y
            && pos.y < table.min.y + self.table.header_height
            && pos.x >= table.min.x
            && pos.x < table.max.x
        {
            let sort = self.interaction.request_sort(0);
            self.ids.sort_unstable();
            if sort.descending {
                self.ids.reverse();
            }
            self.interaction.reconcile(&mut self.table, &self.ids);
            return true;
        }
        false
    }
    fn handle_key_down(&mut self, key: Key, _: Modifiers, ctx: &mut AppContext) -> bool {
        let (_, _, table) = self.areas(ctx.bounds());
        self.interaction
            .key(&mut self.table, table, &self.ids, &key)
    }
}
fn main() {
    if std::env::args().any(|a| a == "--benchmark") {
        let arena = std::env::args().any(|a| a == "--arena");
        if std::env::args().any(|a| a == "--gpu") {
            let mut gpu = GpuBackend::new_headless(1440, 900).expect("requested hardware renderer");
            gpu.set_resource_budget(GpuResourceBudget::ai_shared())
                .unwrap();
            println!("ADAPTER {}", gpu.adapter_summary());
            benchmark(&mut gpu, "GPU", arena);
            let pixels = gpu.read_pixels().unwrap();
            assert!(pixels.iter().any(|p| *p != pixels[0]));
            println!(
                "GPU renderer_owned_estimate_bytes={}",
                gpu.resource_stats().estimated_owned_bytes()
            );
            report_process();
        } else {
            let mut cpu = CpuBackend::new();
            benchmark(&mut cpu, "CPU", arena);
            assert!(cpu.pixels().iter().any(|p| *p != cpu.pixels()[0]));
            report_process();
        }
        return;
    }
    if std::env::args().any(|a| a == "--headless") {
        let mut app = HeadlessAppRunner::new(Showcase::default());
        assert!(app.step_frame() > 0);
        let b = app.ctx.bounds();
        let click = |i| {
            let a = Showcase::default().button_area(b, i);
            a.min + Vec2::new(3.0, 3.0)
        };
        app.click_at(click(1), PointerButton::Primary);
        assert!(!app.app.accepted);
        app.click_at(click(0), PointerButton::Primary);
        app.click_at(click(1), PointerButton::Primary);
        assert!(app.app.accepted);
        let (_, _, table) = app.app.areas(b);
        app.click_at(table.min + Vec2::new(12.0, 38.0), PointerButton::Primary);
        assert_eq!(app.app.interaction.selected_id, Some(1));
        app.click_at(table.min + Vec2::new(12.0, 10.0), PointerButton::Primary);
        app.click_at(table.min + Vec2::new(12.0, 10.0), PointerButton::Primary);
        assert_eq!(app.app.table.selected_row, Some(2));
        assert_eq!(app.app.interaction.selected_id, Some(1));
        for (w, h, scale, light) in [
            (1440, 900, 1.0, false),
            (1280, 720, 1.25, true),
            (720, 480, 1.0, false),
        ] {
            app.app.light = light;
            app.app.density = if light {
                UiDensity::Presentation
            } else {
                UiDensity::Standard
            };
            app.ctx.resize(w, h, scale);
            assert!(app.step_frame() > 0);
            let pixels = app.capture_pixels().expect("CPU frame rendering");
            assert_eq!(pixels.len(), (w * h) as usize);
            assert!(pixels.iter().any(|p| *p != pixels[0]));
            if let Some(dir) = std::env::var_os("KATHAMO_K0_QA_DIR") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).unwrap();
                kathamo::testkit::ScreenshotCapture::save_png(
                    dir.join(format!("scientific-{w}x{h}.png")),
                    &pixels,
                    w,
                    h,
                )
                .unwrap();
            }
        }
        println!("PASS: button validation, stable table selection after sort, CPU pixel rendering at three sizes and DPI scales");
    } else {
        run_native(Showcase::default()).unwrap();
    }
}

fn benchmark<B: RenderBackend>(backend: &mut B, name: &str, arena: bool) {
    const FRAMES: usize = 60;
    let mut app = HeadlessAppRunner::new(Showcase::default());
    app.ctx.cmd_buf.set_text_arena(arena);
    app.ctx.resize(1440, 900, 1.0);
    let mut times = [0u128; FRAMES];
    for i in 0..(FRAMES + 10) {
        let t = std::time::Instant::now();
        assert!(app.step_frame() > 0);
        backend.begin_frame(1440, 900, app.ctx.theme.canvas);
        backend.submit(&app.ctx.cmd_buf);
        let stats = backend.end_frame().expect("benchmark frame rendered");
        assert!(stats.primitives_count > 0);
        if i >= 10 {
            times[i - 10] = t.elapsed().as_micros();
        }
    }
    times.sort_unstable();
    let stats = app.ctx.cmd_buf.frame_text_stats();
    println!("BENCH {name} 1440x900 frames={FRAMES} arena={arena} p50_us={} p95_us={} text_reused={} text_growth={} command_bytes={} arena_bytes={}",times[FRAMES/2],times[FRAMES*95/100],stats.reused,stats.grew,stats.command_capacity_bytes,stats.arena_capacity_bytes);
}
fn report_process() {
    #[cfg(windows)]
    {
        let script=format!("$p=Get-Process -Id {}; Write-Output ('working_set_bytes='+$p.WorkingSet64+' private_bytes='+$p.PrivateMemorySize64+' peak_working_set_bytes='+$p.PeakWorkingSet64+' cpu_seconds='+$p.CPU)",std::process::id());
        if let Ok(out) = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
        {
            if out.status.success() {
                println!("PROCESS {}", String::from_utf8_lossy(&out.stdout).trim());
            }
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status
            .lines()
            .filter(|s| s.starts_with("VmRSS:") || s.starts_with("VmHWM:"))
        {
            println!("PROCESS {line}");
        }
    }
}
