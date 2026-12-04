//! Customer-facing workspace policies: no AI or backend work is performed here.
use crate::{TableColumn, TableView, TextStyle, TypeRole};
use ui_core::{Breakpoint, Color, CornerRadius, Rect, Stroke, Vec2};
use ui_platform::Key;
use ui_render::{CommandBuffer, DrawCommand};
use ui_themes::ThemePalette;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiDensity {
    Compact,
    #[default]
    Standard,
    Presentation,
}
impl UiDensity {
    pub const fn scale(self) -> f32 {
        match self {
            Self::Compact => 0.9,
            Self::Standard => 1.0,
            Self::Presentation => 1.35,
        }
    }
    pub fn text(self, role: TypeRole) -> TextStyle {
        let style = role.style();
        style.at((style.size * self.scale()).round().max(11.0))
    }
    pub fn spacing(self, base: f32) -> f32 {
        (base * self.scale()).round()
    }
    pub fn row_height(self) -> f32 {
        self.spacing(34.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkstationRegions {
    pub navigation: Rect,
    pub content: Rect,
    pub inspector: Option<Rect>,
    pub compact: bool,
}
/// Uses existing breakpoints. Compact screens keep the content visible; the app may open its inspector in an overlay.
pub fn workstation_regions(
    bounds: Rect,
    inspector_open: bool,
    density: UiDensity,
) -> WorkstationRegions {
    let compact = matches!(Breakpoint::from_width(bounds.width()), Breakpoint::Compact);
    let w = bounds.width().max(0.0);
    let nav = density
        .spacing(if compact { 56.0 } else { 216.0 })
        .min(w * 0.24);
    let inspector = if inspector_open && !compact {
        density.spacing(300.0).min(w * 0.30)
    } else {
        0.0
    };
    let left = bounds.min.x + nav;
    let right = bounds.max.x - inspector;
    WorkstationRegions {
        navigation: Rect::from_min_max(bounds.min, Vec2::new(left, bounds.max.y)),
        content: Rect::from_min_max(
            Vec2::new(left, bounds.min.y),
            Vec2::new(right, bounds.max.y),
        ),
        inspector: (inspector > 0.0)
            .then(|| Rect::from_min_max(Vec2::new(right, bounds.min.y), bounds.max)),
        compact,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldError {
    pub field_id: String,
    pub label: String,
    pub message: String,
}
#[derive(Clone, Debug, Default)]
pub struct FormValidation {
    errors: Vec<FieldError>,
}
impl FormValidation {
    pub fn set(&mut self, field_id: &str, label: &str, message: Option<&str>) {
        self.errors.retain(|e| e.field_id != field_id);
        if let Some(message) = message {
            self.errors.push(FieldError {
                field_id: field_id.into(),
                label: label.into(),
                message: message.into(),
            });
        }
    }
    pub fn can_submit(&self) -> bool {
        self.errors.is_empty()
    }
    pub fn errors(&self) -> &[FieldError] {
        &self.errors
    }
    pub fn error(&self, field_id: &str) -> Option<&FieldError> {
        self.errors.iter().find(|e| e.field_id == field_id)
    }
    pub fn field_outline(
        &self,
        cmd: &mut CommandBuffer,
        rect: Rect,
        palette: &ThemePalette,
        field_id: &str,
    ) {
        if self.error(field_id).is_some() {
            cmd.push(DrawCommand::Rect {
                rect,
                fill: Color::TRANSPARENT,
                radius: CornerRadius::same(4.0),
                stroke: Stroke::new(1.5, palette.danger),
            });
        }
    }
    /// Returns first error ID to focus; caller owns the actual form and action.
    pub fn render_summary<'a>(
        &'a self,
        cmd: &mut CommandBuffer,
        rect: Rect,
        palette: &ThemePalette,
        density: UiDensity,
    ) -> Option<&'a str> {
        let first = self.errors.first()?;
        let style = density.text(TypeRole::Body);
        let line = density.spacing(24.0);
        cmd.push(DrawCommand::ClipPush { rect });
        cmd.push(DrawCommand::Rect {
            rect,
            fill: palette.danger.with_alpha(24),
            radius: CornerRadius::same(5.0),
            stroke: Stroke::new(1.0, palette.danger),
        });
        style.draw(
            cmd,
            &format!("Fix {} field(s) before continuing", self.errors.len()),
            rect.min + Vec2::new(8.0, 5.0),
            palette.text,
        );
        for (i, e) in self
            .errors
            .iter()
            .enumerate()
            .take(((rect.height() / line).floor() as usize).saturating_sub(1))
        {
            let s = ui_render::fit_text(
                &format!("{}: {}", e.label, e.message),
                style.size,
                false,
                (rect.width() - 16.0).max(0.0),
            );
            style.draw(
                cmd,
                &s,
                rect.min + Vec2::new(8.0, 5.0 + line * (i + 1) as f32),
                palette.text,
            );
        }
        cmd.push(DrawCommand::ClipPop);
        Some(&first.field_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSort {
    pub column: usize,
    pub descending: bool,
}
/// Row IDs are consumer-owned. Sorting is requested explicitly and performed by the consumer,
/// so large datasets can sort on disk or on a worker rather than block the UI.
#[derive(Debug, Clone, Default)]
pub struct TableInteraction {
    pub selected_id: Option<u64>,
    pub sort: Option<TableSort>,
}
impl TableInteraction {
    pub fn select_at(
        &mut self,
        view: &mut TableView,
        rect: Rect,
        ids: &[u64],
        pointer: Vec2,
    ) -> bool {
        if let Some(row) = view.row_at(rect, ids.len(), pointer) {
            self.selected_id = Some(ids[row]);
            view.selected_row = Some(row);
            true
        } else {
            false
        }
    }
    /// Call after the consumer changes its sorted/filtered index, not every frame.
    pub fn reconcile(&self, view: &mut TableView, ids: &[u64]) {
        view.selected_row = self
            .selected_id
            .and_then(|id| ids.iter().position(|v| *v == id));
    }
    pub fn request_sort(&mut self, column: usize) -> TableSort {
        let descending = self
            .sort
            .is_some_and(|s| s.column == column && !s.descending);
        let sort = TableSort { column, descending };
        self.sort = Some(sort);
        sort
    }
    pub fn key(&mut self, view: &mut TableView, rect: Rect, ids: &[u64], key: &Key) -> bool {
        if ids.is_empty() {
            return false;
        }
        let current = view.selected_row.filter(|i| *i < ids.len());
        let next = match key {
            Key::ArrowDown => current.map_or(0, |i| (i + 1).min(ids.len() - 1)),
            Key::ArrowUp => current.map_or(0, |i| i.saturating_sub(1)),
            _ => return false,
        };
        view.selected_row = Some(next);
        self.selected_id = Some(ids[next]);
        let rows = view.geometry(rect, ids.len());
        let y = next as f64 * rows.row_height;
        view.offset = if y < rows.offset {
            y
        } else if y + rows.row_height > rows.offset + rows.viewport_height {
            y + rows.row_height - rows.viewport_height
        } else {
            rows.offset
        };
        view.offset = view.offset.clamp(0.0, rows.max_scroll());
        true
    }
    /// Resize adjacent weighted columns without changing total weight.
    pub fn resize_pair(
        columns: &mut [TableColumn<'_>],
        left: usize,
        delta_px: f32,
        width: f32,
    ) -> bool {
        if left >= columns.len().saturating_sub(1)
            || !delta_px.is_finite()
            || !width.is_finite()
            || width <= 0.0
            || columns
                .iter()
                .any(|c| !c.weight.is_finite() || c.weight <= 0.0)
        {
            return false;
        }
        let total: f64 = columns.iter().map(|c| c.weight as f64).sum();
        let pair = columns[left].weight as f64 + columns[left + 1].weight as f64;
        let min = (48.0 / width as f64 * total).min(pair / 2.0);
        let new = (columns[left].weight as f64 + delta_px as f64 / width as f64 * total)
            .clamp(min, pair - min);
        if new > f32::MAX as f64 || pair - new > f32::MAX as f64 {
            return false;
        }
        columns[left].weight = new as f32;
        columns[left + 1].weight = (pair - new) as f32;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn area(w: f32) -> Rect {
        Rect::from_min_size(Vec2::ZERO, Vec2::new(w, 240.0))
    }
    #[test]
    fn compact_hides_inspector_without_losing_content() {
        let compact = workstation_regions(area(700.0), true, UiDensity::Presentation);
        assert!(compact.compact && compact.inspector.is_none() && compact.content.width() > 500.0);
        let wide = workstation_regions(area(1440.0), true, UiDensity::Standard);
        assert!(wide.inspector.is_some());
        assert_eq!(wide.content.max.x, wide.inspector.unwrap().min.x);
    }
    #[test]
    fn validation_blocks_until_all_errors_cleared() {
        let mut v = FormValidation::default();
        v.set("lr", "Learning rate", Some("Enter a positive number"));
        v.set("data", "Dataset", Some("Select a dataset"));
        assert!(!v.can_submit());
        v.set("lr", "Learning rate", None);
        assert!(!v.can_submit());
        v.set("data", "Dataset", None);
        assert!(v.can_submit());
    }
    #[test]
    fn selected_id_survives_reorder_and_keyboard_scrolls() {
        let mut i = TableInteraction::default();
        let mut v = TableView::default();
        i.key(&mut v, area(300.0), &[11, 22, 33], &Key::ArrowDown);
        assert_eq!(i.selected_id, Some(11));
        i.reconcile(&mut v, &[22, 33, 11]);
        assert_eq!(v.selected_row, Some(2));
        assert!(!i.request_sort(0).descending);
        assert!(i.request_sort(0).descending);
    }
    #[test]
    fn resize_keeps_width_and_minimum() {
        let mut cols = [
            TableColumn {
                title: "a",
                weight: 1.0,
            },
            TableColumn {
                title: "b",
                weight: 1.0,
            },
        ];
        assert!(TableInteraction::resize_pair(&mut cols, 0, 10000.0, 200.0));
        assert!((cols[0].weight + cols[1].weight - 2.0).abs() < 1e-6);
        assert!(cols[1].weight >= 0.48);
    }
    #[test]
    fn density_increases_type_and_touch_targets() {
        assert!(
            UiDensity::Presentation.text(TypeRole::Body).size
                > UiDensity::Standard.text(TypeRole::Body).size
        );
        assert!(UiDensity::Presentation.row_height() > UiDensity::Compact.row_height());
    }
}
