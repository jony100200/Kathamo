//! Reusable fixed-header, virtualized table. Filtering, sorting and stable row
//! identities belong to the application; this widget never copies the dataset.
use crate::virtual_list::FixedRows;
use ui_core::{CornerRadius, Rect, Stroke, Vec2};
use ui_render::{CommandBuffer, DrawCommand};
use ui_themes::ThemePalette;

#[derive(Clone, Copy, Debug)]
pub struct TableColumn<'a> {
    pub title: &'a str,
    pub weight: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct TableView {
    pub header_height: f32,
    pub row_height: f32,
    pub offset: f64,
    pub selected_row: Option<usize>,
}

impl Default for TableView {
    fn default() -> Self {
        Self {
            header_height: 32.0,
            row_height: 30.0,
            offset: 0.0,
            selected_row: None,
        }
    }
}

impl TableView {
    fn body(&self, rect: Rect) -> Rect {
        let header = if self.header_height.is_finite() {
            self.header_height.clamp(0.0, rect.height().max(0.0))
        } else {
            0.0
        };
        Rect::from_min_max(Vec2::new(rect.min.x, rect.min.y + header), rect.max)
    }

    pub fn geometry(&self, rect: Rect, count: usize) -> FixedRows {
        FixedRows::new(
            count,
            self.row_height as f64,
            self.body(rect).height() as f64,
            self.offset,
        )
    }

    pub fn scroll_by(&mut self, rect: Rect, count: usize, delta: f64) {
        let rows = self.geometry(rect, count);
        self.offset = FixedRows::new(
            count,
            rows.row_height,
            rows.viewport_height,
            rows.offset + if delta.is_finite() { delta } else { 0.0 },
        )
        .offset;
    }

    pub fn row_at(&self, rect: Rect, count: usize, pos: Vec2) -> Option<usize> {
        let body = self.body(rect);
        if pos.x < body.min.x || pos.x >= body.max.x || !pos.x.is_finite() {
            return None;
        }
        self.geometry(rect, count)
            .row_at((pos.y - body.min.y) as f64)
    }

    /// Draws visible rows only. Column weights divide the available width.
    pub fn render<F>(
        &self,
        cmd: &mut CommandBuffer,
        rect: Rect,
        palette: &ThemePalette,
        columns: &[TableColumn<'_>],
        count: usize,
        mut cell: F,
    ) where
        F: FnMut(usize, usize) -> String,
    {
        if columns.is_empty()
            || rect.width() <= 0.0
            || rect.height() <= 0.0
            || !rect.width().is_finite()
            || !rect.height().is_finite()
        {
            return;
        }
        let body = self.body(rect);
        let rows = self.geometry(rect, count);
        let weight = |c: &TableColumn<'_>| {
            if c.weight.is_finite() && c.weight > 0.0 {
                c.weight as f64
            } else {
                1.0
            }
        };
        let total: f64 = columns.iter().map(weight).sum();
        let mut edges = Vec::with_capacity(columns.len() + 1);
        edges.push(rect.min.x);
        let mut fraction = 0.0;
        for c in columns {
            fraction += weight(c) / total;
            edges.push(rect.min.x + rect.width() * fraction.min(1.0) as f32);
        }
        *edges.last_mut().unwrap() = rect.max.x;
        let fill = |cmd: &mut CommandBuffer, rect, color| {
            cmd.push(DrawCommand::Rect {
                rect,
                fill: color,
                radius: CornerRadius::ZERO,
                stroke: Stroke::NONE,
            })
        };
        fill(cmd, rect, palette.surface);
        let draw_cell =
            |cmd: &mut CommandBuffer, col: usize, y: f32, h: f32, text: String, header: bool| {
                let r =
                    Rect::from_min_max(Vec2::new(edges[col], y), Vec2::new(edges[col + 1], y + h));
                if r.width() <= 12.0 || h < 12.0 {
                    return;
                }
                cmd.push(DrawCommand::ClipPush { rect: r });
                cmd.push(DrawCommand::Text {
                    text,
                    pos: Vec2::new(r.min.x + 6.0, y + (h - 13.0).max(0.0) * 0.5),
                    size: 12.0,
                    color: if header {
                        palette.text_muted
                    } else {
                        palette.text
                    },
                    strong: header,
                });
                cmd.push(DrawCommand::ClipPop);
            };
        cmd.push(DrawCommand::ClipPush { rect: body });
        for row in rows.visible(0) {
            let y = body.min.y + rows.row_y(row);
            let h = rows.row_height as f32;
            if self.selected_row == Some(row) || row % 2 == 1 {
                fill(
                    cmd,
                    Rect::from_min_size(Vec2::new(body.min.x, y), Vec2::new(body.width(), h)),
                    if self.selected_row == Some(row) {
                        palette.accent.with_alpha(45)
                    } else {
                        palette.elevated.with_alpha(55)
                    },
                );
            }
            for col in 0..columns.len() {
                draw_cell(cmd, col, y, h, cell(row, col), false);
            }
        }
        cmd.push(DrawCommand::ClipPop);
        let head = Rect::from_min_max(rect.min, Vec2::new(rect.max.x, body.min.y));
        fill(cmd, head, palette.elevated);
        for (col, c) in columns.iter().enumerate() {
            draw_cell(
                cmd,
                col,
                head.min.y,
                head.height(),
                c.title.to_owned(),
                true,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn area() -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::new(200.0, 92.0))
    }
    #[test]
    fn header_is_not_a_row_and_scroll_hit_agrees_with_geometry() {
        let mut t = TableView::default();
        assert_eq!(t.row_at(area(), 100, Vec2::new(10.0, 31.0)), None);
        t.scroll_by(area(), 100, 75.0);
        assert_eq!(t.row_at(area(), 100, Vec2::new(10.0, 32.0)), Some(2));
        assert_eq!(t.row_at(area(), 100, Vec2::new(10.0, 47.0)), Some(3));
        assert_eq!(t.row_at(area(), 100, Vec2::new(200.0, 47.0)), None);
    }
    #[test]
    fn million_rows_only_request_visible_cells() {
        let t = TableView {
            offset: 300_000.0,
            ..Default::default()
        };
        let mut calls = Vec::new();
        let mut cmd = CommandBuffer::default();
        t.render(
            &mut cmd,
            area(),
            &ThemePalette::dark(),
            &[
                TableColumn {
                    title: "Name",
                    weight: 2.0,
                },
                TableColumn {
                    title: "Status",
                    weight: 1.0,
                },
            ],
            1_000_000,
            |row, col| {
                calls.push((row, col));
                String::new()
            },
        );
        assert_eq!(calls, [(10000, 0), (10000, 1), (10001, 0), (10001, 1)]);
    }
}
