//! Opt-in headless frame encoding benchmark using the shipped SDK demonstration apps.
//! Run: cargo test -p kathamo --test frame_storage_bench -- --ignored --nocapture --test-threads=1
#![allow(dead_code)]
#[path = "../../examples/creative_2d.rs"]
mod creative_2d;
#[path = "../../examples/procedural_editor.rs"]
mod procedural_editor;
#[path = "../../examples/spatial_3d.rs"]
mod spatial_3d;
#[path = "../../examples/video_editor.rs"]
mod video_editor;
use kathamo::prelude::*;
use std::time::Instant;

fn bench<A: KathamoApp>(name: &str, make: impl Fn() -> A) {
    const FRAMES: usize = 1000;
    if std::env::var("KATHAMO_BENCH_APP").is_ok_and(|v| v != name) {
        return;
    }
    for mode in ["owned", "pool", "arena"] {
        if std::env::var("KATHAMO_BENCH_MODE").is_ok_and(|v| v != mode) {
            continue;
        }
        let mut app = HeadlessAppRunner::new(make());
        app.ctx.cmd_buf.set_text_recycling(mode == "pool");
        app.ctx.cmd_buf.set_text_arena(mode == "arena");
        for _ in 0..100 {
            app.step_frame();
        }
        let mut durations = Vec::with_capacity(FRAMES);
        let (
            mut reuse,
            mut growth,
            mut commands,
            mut retained,
            mut slots,
            mut arena_bytes,
            mut arena_texts,
        ) = (0, 0, 0, 0, 0, 0, 0);
        for _ in 0..FRAMES {
            let begin = Instant::now();
            commands += app.step_frame();
            durations.push(begin.elapsed().as_nanos());
            let stats = app.ctx.cmd_buf.frame_text_stats();
            reuse += stats.reused;
            growth += stats.grew;
            retained = retained.max(stats.retained_bytes);
            slots = slots.max(stats.command_capacity_bytes);
            arena_bytes = arena_bytes.max(stats.arena_capacity_bytes);
            arena_texts += stats.arena_texts;
        }
        durations.sort_unstable();
        println!("BENCH {name} mode={mode} frames={FRAMES} p50_us={:.2} p95_us={:.2} commands_per_frame={} reuse={} growth={} retained_bytes={} command_capacity_bytes={} arena_capacity_bytes={arena_bytes} arena_texts={arena_texts}",durations[FRAMES/2] as f64/1000.0,durations[FRAMES*95/100] as f64/1000.0,commands/FRAMES,reuse,growth,retained,slots);
        assert!(commands > 0);
        // Query the host only outside the timed loop; no platform-specific unsafe code.
        #[cfg(windows)]
        if std::env::var_os("KATHAMO_BENCH_APP").is_some() {
            let script=format!("$p=Get-Process -Id {}; Write-Output ('working_set_bytes='+$p.WorkingSet64+' private_bytes='+$p.PrivateMemorySize64)",std::process::id());
            if let Ok(out) = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .output()
            {
                if out.status.success() {
                    println!(
                        "PROCESS {name} mode={mode} {}",
                        String::from_utf8_lossy(&out.stdout).trim()
                    );
                }
            }
        }
        std::hint::black_box(&app);
    }
}

#[test]
#[ignore = "explicit performance run, not a timing-gated unit test"]
fn shipped_editor_frame_storage() {
    kathamo::core::motion::set_instant(true);
    bench("creative_2d", creative_2d::Creative2dEditorApp::new);
    bench("spatial_3d", spatial_3d::Spatial3dEditorApp::new);
    bench(
        "procedural_editor",
        procedural_editor::ProceduralGraphEditorApp::new,
    );
    bench("video_editor", video_editor::VideoEditorApp::new);
}
