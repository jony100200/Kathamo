//! Scientific presentation helpers. All values are supplied by the application.
use crate::{draw_line_plot, PlotBounds, PlotSeries, TypeRole};
use ui_core::{Color, CornerRadius, Rect, Stroke, Vec2};
use ui_render::{CommandBuffer, DrawCommand};
use ui_themes::ThemePalette;

#[derive(Clone, Copy)]
pub struct NamedSeries<'a> {
    pub name: &'a str,
    pub series: PlotSeries<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleHit {
    pub series: usize,
    pub sample: (f64, f64),
    pub position: Vec2,
}

pub fn nearest_sample(
    rect: Rect,
    bounds: PlotBounds,
    series: &[NamedSeries<'_>],
    pointer: Vec2,
    radius: f32,
) -> Option<SampleHit> {
    if !rect.contains(pointer) || !radius.is_finite() || radius < 0.0 {
        return None;
    }
    let mut best = radius * radius;
    let mut hit = None;
    for (index, s) in series.iter().enumerate() {
        for &sample in s.series.points {
            if let Some(position) = bounds.project(rect, sample) {
                let dx = pointer.x - position.x;
                let dy = pointer.y - position.y;
                let d = dx * dx + dy * dy;
                if d <= best {
                    best = d;
                    hit = Some(SampleHit {
                        series: index,
                        sample,
                        position,
                    });
                }
            }
        }
    }
    hit
}

fn text(cmd: &mut CommandBuffer, p: Vec2, value: &str, width: f32, palette: &ThemePalette) {
    if width <= 0.0 {
        return;
    }
    let style = TypeRole::Caption.style();
    let s = ui_render::fit_text(value, style.size, false, width);
    style.draw(cmd, &s, p, palette.text);
}
fn fill(cmd: &mut CommandBuffer, rect: Rect, color: Color) {
    cmd.push(DrawCommand::Rect {
        rect,
        fill: color,
        radius: CornerRadius::same(3.0),
        stroke: Stroke::NONE,
    });
}

/// Labeled linear axes and compact legend; returns exact nearest measured sample, not an interpolation.
/// Caller can provide a bounded history for high-frequency streams.
pub fn scientific_chart(
    cmd: &mut CommandBuffer,
    rect: Rect,
    palette: &ThemePalette,
    series: &[NamedSeries<'_>],
    x_label: &str,
    y_label: &str,
    pointer: Option<Vec2>,
) -> Option<SampleHit> {
    if !rect.width().is_finite()
        || !rect.height().is_finite()
        || rect.width() < 180.0
        || rect.height() < 132.0
    {
        return None;
    }
    let plot = Rect::from_min_max(
        rect.min + Vec2::new(62.0, 42.0),
        rect.max - Vec2::new(12.0, 35.0),
    );
    cmd.push(DrawCommand::ClipPush { rect });
    let raw: Vec<_> = series.iter().map(|s| s.series).collect();
    let bounds = draw_line_plot(cmd, plot, palette, &raw);
    text(
        cmd,
        rect.min + Vec2::new(4.0, 3.0),
        y_label,
        rect.width() - 8.0,
        palette,
    );
    let mut x = rect.min.x + 6.0;
    for s in series {
        let width = TypeRole::Caption.style().measure(s.name) + 24.0;
        if x + width > rect.max.x {
            break;
        }
        fill(
            cmd,
            Rect::from_min_size(Vec2::new(x, rect.min.y + 24.0), Vec2::new(9.0, 9.0)),
            s.series.color,
        );
        text(
            cmd,
            Vec2::new(x + 13.0, rect.min.y + 22.0),
            s.name,
            width - 13.0,
            palette,
        );
        x += width;
    }
    text(
        cmd,
        Vec2::new(plot.min.x, rect.max.y - 14.0),
        x_label,
        plot.width(),
        palette,
    );
    let mut hit = None;
    if let Some(b) = bounds {
        for i in 0..=4 {
            let t = i as f64 / 4.0;
            let y = b.y.0 * t + b.y.1 * (1.0 - t);
            text(
                cmd,
                Vec2::new(
                    rect.min.x + 2.0,
                    plot.min.y + plot.height() * t as f32 - 5.0,
                ),
                &format!("{y:.3}"),
                57.0,
                palette,
            );
            if i % 2 == 0 {
                let v = b.x.0 * (1.0 - t) + b.x.1 * t;
                let left = (plot.min.x + plot.width() * t as f32 - 20.0)
                    .clamp(plot.min.x, (rect.max.x - 57.0).max(plot.min.x));
                text(
                    cmd,
                    Vec2::new(left, plot.max.y + 4.0),
                    &format!("{v:.2}"),
                    55.0,
                    palette,
                );
            }
        }
        hit = pointer.and_then(|p| nearest_sample(plot, b, series, p, 14.0));
        if let Some(h) = hit {
            let label = format!(
                "{}: {} = {}, {} = {}",
                series[h.series].name, x_label, h.sample.0, y_label, h.sample.1
            );
            let width = (TypeRole::Caption.style().measure(&label) + 16.0).min(rect.width() - 8.0);
            let left = (h.position.x + 8.0)
                .min(rect.max.x - width - 4.0)
                .max(rect.min.x + 4.0);
            let top = (h.position.y - 25.0).max(rect.min.y);
            fill(
                cmd,
                Rect::from_min_size(Vec2::new(left, top), Vec2::new(width, 22.0)),
                palette.elevated_high,
            );
            text(
                cmd,
                Vec2::new(left + 7.0, top + 5.0),
                &label,
                width - 14.0,
                palette,
            );
        }
    } else {
        text(
            cmd,
            plot.min + Vec2::new(8.0, 8.0),
            "No measured samples",
            plot.width() - 16.0,
            palette,
        );
    }
    cmd.push(DrawCommand::ClipPop);
    hit
}

#[derive(Clone, Copy)]
pub struct BenchmarkBar<'a> {
    pub name: &'a str,
    pub value: f64,
    pub color: Color,
}

/// Positive benchmark values share a true zero baseline; missing values are labeled, never drawn as zero.
pub fn benchmark_bars(
    cmd: &mut CommandBuffer,
    rect: Rect,
    palette: &ThemePalette,
    bars: &[BenchmarkBar<'_>],
    unit: &str,
) {
    if rect.width() < 160.0
        || rect.height() < 18.0
        || !rect.width().is_finite()
        || !rect.height().is_finite()
    {
        return;
    }
    let max = bars
        .iter()
        .filter(|b| b.value.is_finite() && b.value >= 0.0)
        .map(|b| b.value)
        .fold(0.0, f64::max);
    let label_w = rect.width() * 0.30;
    let track_w = rect.width() * 0.43;
    cmd.push(DrawCommand::ClipPush { rect });
    for (i, b) in bars
        .iter()
        .take((rect.height() / 26.0).floor() as usize)
        .enumerate()
    {
        let y = rect.min.y + 26.0 * i as f32;
        text(
            cmd,
            Vec2::new(rect.min.x + 4.0, y + 5.0),
            b.name,
            label_w - 8.0,
            palette,
        );
        let track = Rect::from_min_size(
            Vec2::new(rect.min.x + label_w, y + 6.0),
            Vec2::new(track_w, 12.0),
        );
        fill(cmd, track, palette.elevated);
        let valid = b.value.is_finite() && b.value >= 0.0;
        if valid && max > 0.0 && b.value > 0.0 {
            fill(
                cmd,
                Rect::from_min_size(track.min, Vec2::new(track_w * (b.value / max) as f32, 12.0)),
                b.color,
            );
        }
        let label = if valid {
            format!("{} {}", b.value, unit)
        } else {
            "N/A".into()
        };
        text(
            cmd,
            Vec2::new(track.max.x + 8.0, y + 5.0),
            &label,
            rect.max.x - track.max.x - 8.0,
            palette,
        );
    }
    cmd.push(DrawCommand::ClipPop);
}

/// Compact history using the existing plot implementation; no axes or legend.
pub fn sparkline(
    cmd: &mut CommandBuffer,
    rect: Rect,
    palette: &ThemePalette,
    series: PlotSeries<'_>,
) -> Option<PlotBounds> {
    draw_line_plot(cmd, rect, palette, &[series])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn area() -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::new(400.0, 240.0))
    }
    #[test]
    fn nearest_is_real_sample_not_interpolated() {
        let points = [(0.0, 1.0), (10.0, 3.0), (11.0, f64::NAN)];
        let series = [NamedSeries {
            name: "Loss",
            series: PlotSeries {
                points: &points,
                color: Color::WHITE,
            },
        }];
        let b = PlotBounds::from_series(&[series[0].series]).unwrap();
        let h = nearest_sample(area(), b, &series, Vec2::new(399.0, 1.0), 5.0).unwrap();
        assert_eq!(h.sample, (10.0, 3.0));
        assert!(nearest_sample(area(), b, &series, Vec2::new(200.0, 120.0), 5.0).is_none());
    }
    #[test]
    fn missing_and_zero_bars_are_not_positive_fills() {
        let mut cmd = CommandBuffer::default();
        let bars = [
            BenchmarkBar {
                name: "zero",
                value: 0.0,
                color: Color::WHITE,
            },
            BenchmarkBar {
                name: "missing",
                value: f64::NAN,
                color: Color::WHITE,
            },
        ];
        benchmark_bars(&mut cmd, area(), &ThemePalette::dark(), &bars, "tok/s");
        assert!(!cmd
            .commands()
            .iter()
            .any(|c| matches!(c,DrawCommand::Rect{fill,..} if *fill==Color::WHITE)));
        assert!(cmd
            .commands()
            .iter()
            .any(|c| matches!(c,DrawCommand::StyledText{text,..} if text=="N/A")));
    }
    #[test]
    fn empty_chart_has_explicit_state() {
        let mut cmd = CommandBuffer::default();
        assert!(scientific_chart(
            &mut cmd,
            area(),
            &ThemePalette::dark(),
            &[],
            "Step",
            "Loss",
            None
        )
        .is_none());
        assert!(cmd
            .commands()
            .iter()
            .any(|c| matches!(c,DrawCommand::StyledText{text,..} if text=="No measured samples")));
    }
}
