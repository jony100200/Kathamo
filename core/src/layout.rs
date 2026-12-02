//! Layout solver primitives: directional stacking, flex sizing, and responsive breakpoints.

use crate::math::{Rect, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Breakpoint {
    Compact, // < 900px
    #[default]
    Standard, // 900px - 1440px
    Wide,    // > 1440px
}

impl Breakpoint {
    pub fn from_width(width: f32) -> Self {
        if width < 900.0 {
            Self::Compact
        } else if width <= 1440.0 {
            Self::Standard
        } else {
            Self::Wide
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SizeConstraint {
    #[default]
    Auto,
    Fixed(f32),
    Flex(f32),
    Clamped {
        min: f32,
        preferred: f32,
        max: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutItem {
    pub size: SizeConstraint,
    pub cross_align: Alignment,
}

/// Infallible linear box layout solver.
pub fn resolve_stack_layout(
    bounds: Rect,
    direction: Direction,
    gap: f32,
    items: &[SizeConstraint],
) -> Vec<Rect> {
    let mut results = Vec::with_capacity(items.len());
    visit_stack_layout(bounds, direction, gap, items.iter().copied(), |_, rect| {
        results.push(rect);
    });
    results
}

/// Visit stack rectangles in order without allocating an intermediate collection.
/// The iterator is traversed twice: once for sizing and once for placement.
pub fn visit_stack_layout(
    bounds: Rect,
    direction: Direction,
    gap: f32,
    items: impl ExactSizeIterator<Item = SizeConstraint> + Clone,
    mut visit: impl FnMut(usize, Rect),
) {
    if items.len() == 0 {
        return;
    }
    let gap = if gap.is_finite() { gap } else { 0.0 };
    let total_main = match direction {
        Direction::Horizontal => bounds.width(),
        Direction::Vertical => bounds.height(),
    };
    let cross_size = match direction {
        Direction::Horizontal => bounds.height(),
        Direction::Vertical => bounds.width(),
    };

    let gap_total = gap * (items.len().saturating_sub(1) as f32);
    let mut fixed_sum = 0.0_f32;
    let mut flex_weight_sum = 0.0_f32;

    for item in items.clone() {
        match item {
            SizeConstraint::Flex(w) => flex_weight_sum += finite_nonnegative(w),
            _ => fixed_sum += fixed_main_size(item),
        }
    }

    let remaining_main = (total_main - fixed_sum - gap_total).max(0.0);
    let mut current_offset = 0.0_f32;
    for (index, item) in items.enumerate() {
        let item_main_size = match item {
            SizeConstraint::Flex(w) if flex_weight_sum > 0.0 => {
                remaining_main * (finite_nonnegative(w) / flex_weight_sum)
            }
            SizeConstraint::Flex(_) => 0.0,
            _ => fixed_main_size(item),
        };

        let rect = match direction {
            Direction::Horizontal => Rect::from_min_size(
                Vec2::new(bounds.min.x + current_offset, bounds.min.y),
                Vec2::new(item_main_size, cross_size),
            ),
            Direction::Vertical => Rect::from_min_size(
                Vec2::new(bounds.min.x, bounds.min.y + current_offset),
                Vec2::new(cross_size, item_main_size),
            ),
        };

        visit(index, rect);
        current_offset += item_main_size + gap;
    }
}

fn finite_nonnegative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn fixed_main_size(item: SizeConstraint) -> f32 {
    match item {
        SizeConstraint::Fixed(value) => finite_nonnegative(value),
        SizeConstraint::Clamped {
            min,
            preferred,
            max,
        } => {
            let min = finite_nonnegative(min);
            let max = if max == f32::INFINITY {
                max
            } else {
                finite_nonnegative(max).max(min)
            };
            finite_nonnegative(preferred).clamp(min, max)
        }
        SizeConstraint::Auto => 32.0,
        SizeConstraint::Flex(_) => 0.0,
    }
}

/// Grid geometry independent of the renderer. Rows accept the same constraints as
/// stacked layouts, and incomplete final rows remain aligned with earlier rows.
pub fn resolve_grid_layout(
    bounds: Rect,
    columns: usize,
    column_gap: f32,
    row_gap: f32,
    row_sizes: &[SizeConstraint],
    item_count: usize,
) -> Vec<Rect> {
    if item_count == 0 {
        return Vec::new();
    }
    let cols = columns.max(1).min(item_count);
    let rows = item_count.div_ceil(cols);
    let gx = if column_gap.is_finite() {
        column_gap.max(0.0)
    } else {
        0.0
    };
    let gy = if row_gap.is_finite() {
        row_gap.max(0.0)
    } else {
        0.0
    };
    let width = ((bounds.width().max(0.0) - gx * (cols - 1) as f32) / cols as f32).max(0.0);
    let sizes = (0..rows).map(|i| {
        row_sizes
            .get(i)
            .copied()
            .unwrap_or(SizeConstraint::Flex(1.0))
    });
    let mut cells = Vec::with_capacity(item_count);
    visit_stack_layout(bounds, Direction::Vertical, gy, sizes, |row, rect| {
        let count = cols.min(item_count - row * cols);
        for col in 0..count {
            cells.push(Rect::from_min_size(
                Vec2::new(bounds.min.x + col as f32 * (width + gx), rect.min.y),
                Vec2::new(width, rect.height()),
            ));
        }
    });
    cells
}

/// Wrap items into as many visual rows as needed without silently squeezing controls.
/// Suitable for resizable toolbars, command palettes, or adaptive form sections.
pub fn resolve_wrap_layout(
    bounds: Rect,
    sizes: &[Vec2],
    column_gap: f32,
    row_gap: f32,
) -> Vec<Rect> {
    let gap_x = if column_gap.is_finite() {
        column_gap.max(0.0)
    } else {
        0.0
    };
    let gap_y = if row_gap.is_finite() {
        row_gap.max(0.0)
    } else {
        0.0
    };
    let mut results = Vec::with_capacity(sizes.len());
    let mut x = bounds.min.x;
    let mut y = bounds.min.y;
    let mut row_height = 0.0_f32;
    for size in sizes {
        let width = if size.x.is_finite() {
            size.x.max(0.0)
        } else {
            0.0
        };
        let height = if size.y.is_finite() {
            size.y.max(0.0)
        } else {
            0.0
        };
        if x > bounds.min.x && x + width > bounds.max.x {
            x = bounds.min.x;
            y += row_height + gap_y;
            row_height = 0.0;
        }
        results.push(Rect::from_min_size(
            Vec2::new(x, y),
            Vec2::new(width.min(bounds.width().max(0.0)), height),
        ));
        x += width + gap_x;
        row_height = row_height.max(height);
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_layout_respects_constraints_and_gaps() {
        let bounds = Rect::from_min_size(Vec2::ZERO, Vec2::new(300.0, 100.0));
        let items = [
            SizeConstraint::Fixed(50.0),
            SizeConstraint::Flex(1.0),
            SizeConstraint::Fixed(50.0),
        ];
        let rects = resolve_stack_layout(bounds, Direction::Horizontal, 10.0, &items);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].width(), 50.0);
        // remaining = 300 - 50 - 50 - (2 * 10) = 180
        assert_eq!(rects[1].width(), 180.0);
        assert_eq!(rects[2].width(), 50.0);
    }
    #[test]
    fn clamped_sizes_reserve_actual_space_and_do_not_panic() {
        let b = Rect::from_min_size(Vec2::ZERO, Vec2::new(300.0, 40.0));
        let items = [
            SizeConstraint::Clamped {
                min: 60.0,
                preferred: 20.0,
                max: 100.0,
            },
            SizeConstraint::Clamped {
                min: -10.0,
                preferred: 50.0,
                max: -5.0,
            },
            SizeConstraint::Flex(1.0),
        ];
        let rects = resolve_stack_layout(b, Direction::Horizontal, 10.0, &items);
        assert_eq!(rects[0].width(), 60.0);
        assert_eq!(rects[1].width(), 0.0);
        assert_eq!(rects[2].width(), 220.0);
        assert_eq!(rects[2].max.x, b.max.x);
    }

    #[test]
    fn streamed_grid_matches_explicit_rows() {
        let b = Rect::from_min_size(Vec2::new(11.0, 19.0), Vec2::new(315.0, 200.0));
        let row_sizes = [SizeConstraint::Fixed(40.0), SizeConstraint::Flex(2.0)];
        let rows = resolve_stack_layout(
            b,
            Direction::Vertical,
            7.0,
            &[row_sizes[0], row_sizes[1], SizeConstraint::Flex(1.0)],
        );
        let cells = resolve_grid_layout(b, 3, 4.0, 7.0, &row_sizes, 7);
        assert_eq!(cells.len(), 7);
        for (index, cell) in cells.iter().enumerate() {
            let row = rows[index / 3];
            assert_eq!(cell.min.y, row.min.y);
            assert_eq!(cell.height(), row.height());
            assert!((cell.min.x - (11.0 + (index % 3) as f32 * (307.0 / 3.0 + 4.0))).abs() < 0.001);
        }
        assert!(resolve_grid_layout(b, 0, 0.0, 0.0, &[], 0).is_empty());
    }

    #[test]
    fn visitor_matches_collected_stack() {
        let b = Rect::from_min_size(Vec2::new(3.0, 5.0), Vec2::new(320.0, 180.0));
        let items = [
            SizeConstraint::Auto,
            SizeConstraint::Flex(2.0),
            SizeConstraint::Fixed(12.0),
        ];
        let mut actual = [Rect::ZERO; 3];
        visit_stack_layout(
            b,
            Direction::Vertical,
            4.0,
            items.iter().copied(),
            |i, rect| {
                actual[i] = rect;
            },
        );
        assert_eq!(
            actual.as_slice(),
            resolve_stack_layout(b, Direction::Vertical, 4.0, &items)
        );
    }

    #[test]
    fn grid_and_wrap_respect_resizing() {
        let b = Rect::from_min_size(Vec2::ZERO, Vec2::new(320.0, 200.0));
        let cells = resolve_grid_layout(
            b,
            2,
            10.0,
            10.0,
            &[SizeConstraint::Flex(1.0), SizeConstraint::Flex(1.0)],
            3,
        );
        assert_eq!(cells.len(), 3);
        assert!((cells[0].width() - 155.0).abs() < 0.01);
        assert_eq!(cells[2].min.x, 0.0);
        let wrapped = resolve_wrap_layout(
            b,
            &[Vec2::new(190.0, 40.0), Vec2::new(190.0, 40.0)],
            8.0,
            5.0,
        );
        assert_eq!(wrapped[1].min.y, 45.0);
    }
}
