//! Native numeric time-series plot. Samples and labels are owned by the application.
//! Missing/non-finite samples break the line; no synthetic data is generated.
use ui_core::{Color, CornerRadius, Rect, Stroke, Vec2};
use ui_render::{CommandBuffer, DrawCommand};
use ui_themes::ThemePalette;

#[derive(Debug, Clone, Copy)]
pub struct PlotSeries<'a> {
    pub points: &'a [(f64, f64)],
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlotBounds {
    pub x: (f64, f64),
    pub y: (f64, f64),
}

fn expand(lo: f64, hi: f64) -> (f64, f64) {
    if lo == hi {
        let pad = (lo.abs() * 0.05).max(0.5);
        ((lo - pad).max(-f64::MAX), (hi + pad).min(f64::MAX))
    } else {
        (lo, hi)
    }
}

impl PlotBounds {
    pub fn from_series(series: &[PlotSeries<'_>]) -> Option<Self> {
        let mut x = (f64::INFINITY, f64::NEG_INFINITY);
        let mut y = x;
        for &(a, b) in series.iter().flat_map(|s| s.points.iter()) {
            if a.is_finite() && b.is_finite() {
                x = (x.0.min(a), x.1.max(a));
                y = (y.0.min(b), y.1.max(b));
            }
        }
        x.0.is_finite().then(|| Self {
            x: expand(x.0, x.1),
            y: expand(y.0, y.1),
        })
    }

    /// Shared geometry for rendering and application-owned tooltip hit testing.
    pub fn project(self, rect: Rect, sample: (f64, f64)) -> Option<Vec2> {
        fn fraction(value: f64, (lo, hi): (f64, f64)) -> Option<f32> {
            if !value.is_finite() || !lo.is_finite() || !hi.is_finite() || hi <= lo {
                return None;
            }
            // Scaling first avoids overflow for ranges spanning extreme f64 values.
            let scale = lo.abs().max(hi.abs()).max(1.0);
            let span = hi / scale - lo / scale;
            let f = if (hi - lo).is_finite() {
                (value - lo) / (hi - lo)
            } else {
                (value / scale - lo / scale) / span
            };
            f.is_finite().then_some(f.clamp(0.0, 1.0) as f32)
        }
        let x = fraction(sample.0, self.x)?;
        let y = fraction(sample.1, self.y)?;
        if !rect.width().is_finite()
            || !rect.height().is_finite()
            || rect.width() <= 0.0
            || rect.height() <= 0.0
        {
            return None;
        }
        Some(Vec2::new(
            rect.min.x + x * rect.width(),
            rect.max.y - y * rect.height(),
        ))
    }
}

/// Draws a themed, clipped line plot with automatic shared axes.
/// Returns the actual bounds, or None for empty/invalid data.
/// Callers can draw axis labels using those bounds and supply downsampled data for large histories.
pub fn draw_line_plot(
    cmd: &mut CommandBuffer,
    rect: Rect,
    palette: &ThemePalette,
    series: &[PlotSeries<'_>],
) -> Option<PlotBounds> {
    if !rect.width().is_finite()
        || !rect.height().is_finite()
        || rect.width() <= 0.0
        || rect.height() <= 0.0
    {
        return None;
    }
    cmd.push(DrawCommand::Rect {
        rect,
        fill: palette.surface,
        radius: CornerRadius::ZERO,
        stroke: Stroke::new(1.0, palette.border),
    });
    let bounds = PlotBounds::from_series(series)?;
    cmd.push(DrawCommand::ClipPush { rect });
    for i in 1..4 {
        let y = rect.min.y + rect.height() * i as f32 / 4.0;
        cmd.push(DrawCommand::Line {
            start: Vec2::new(rect.min.x, y),
            end: Vec2::new(rect.max.x, y),
            stroke: Stroke::new(1.0, palette.border),
        });
    }
    for s in series {
        let mut previous = None;
        for &point in s.points {
            let next = bounds.project(rect, point);
            if let Some(end) = next {
                if let Some(start) = previous {
                    cmd.push(DrawCommand::Line {
                        start,
                        end,
                        stroke: Stroke::new(1.5, s.color),
                    });
                } else {
                    // A singleton or a new segment still has a visible marker.
                    cmd.push(DrawCommand::Rect {
                        rect: Rect::from_min_size(end - Vec2::splat(1.5), Vec2::splat(3.0)),
                        fill: s.color,
                        radius: CornerRadius::same(1.5),
                        stroke: Stroke::NONE,
                    });
                }
            }
            previous = next;
        }
    }
    cmd.push(DrawCommand::ClipPop);
    Some(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect() -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::new(100.0, 80.0))
    }
    const C: Color = Color::rgb(12, 34, 56);

    #[test]
    fn shared_axes_preserve_irregular_step_spacing() {
        let a = [(0.0, 10.0), (1.0, 5.0), (10.0, 0.0)];
        let b = [(2.0, 20.0)];
        let bounds = PlotBounds::from_series(&[
            PlotSeries {
                points: &a,
                color: C,
            },
            PlotSeries {
                points: &b,
                color: C,
            },
        ])
        .unwrap();
        assert_eq!(bounds.x, (0.0, 10.0));
        assert_eq!(bounds.y, (0.0, 20.0));
        assert_eq!(bounds.project(rect(), a[1]), Some(Vec2::new(10.0, 60.0)));
    }
    #[test]
    fn empty_and_invalid_data_have_no_bounds() {
        assert_eq!(PlotBounds::from_series(&[]), None);
        let a = [(0.0, f64::NAN), (f64::INFINITY, 4.0)];
        assert_eq!(
            PlotBounds::from_series(&[PlotSeries {
                points: &a,
                color: C
            }]),
            None
        );
    }
    #[test]
    fn constant_and_extreme_ranges_are_finite() {
        let a = [(7.0, 3.0)];
        let bounds = PlotBounds::from_series(&[PlotSeries {
            points: &a,
            color: C,
        }])
        .unwrap();
        assert_eq!(bounds.project(rect(), a[0]), Some(Vec2::new(50.0, 40.0)));
        let b = PlotBounds {
            x: (-f64::MAX, f64::MAX),
            y: (0.0, 1.0),
        };
        assert_eq!(b.project(rect(), (0.0, 0.5)), Some(Vec2::new(50.0, 40.0)));
    }
    #[test]
    fn missing_samples_do_not_connect_segments() {
        let a = [(0.0, 0.0), (1.0, 1.0), (2.0, f64::NAN), (3.0, 1.0)];
        let mut cmd = CommandBuffer::default();
        draw_line_plot(
            &mut cmd,
            rect(),
            &ThemePalette::dark(),
            &[PlotSeries {
                points: &a,
                color: C,
            }],
        )
        .unwrap();
        assert_eq!(cmd.commands().iter().filter(|c| matches!(c, DrawCommand::Line { stroke, .. } if *stroke == Stroke::new(1.5, C))).count(), 1);
        assert!(matches!(cmd.commands().last(), Some(DrawCommand::ClipPop)));
    }
}
