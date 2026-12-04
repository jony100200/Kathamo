//! Render-and-interact runtime for DesignDocument. Application-neutral: widgets emit actions;
//! the consuming application owns business logic and supplies/observes bound values.

use std::collections::HashMap;
use std::sync::Arc;

use ui_core::{CornerRadius, Rect, Stroke, TextEditBuffer, Vec2};
use ui_platform::{ImeEvent, Key, Modifiers, PointerButton, PointerState};
use ui_render::{CommandBuffer, DrawCommand};
use ui_themes::ThemePalette;
use ui_widgets::controls::{render_button, ButtonStyle};
use ui_widgets::input::{render_text_input, render_toggle};
use ui_widgets::{
    CanvasHost, ChatTranscript, HierarchyTree, MarkdownView, NodeEditor, StrokeHistory, Timeline,
};

use crate::components::{AssetBrowser, ConsoleView};
use crate::designer::{
    next_change_token, DesignDocument, DesignElement, DesignKind, DesignPlacement,
    VersionedDesignDocument,
};

#[derive(Clone, Debug, PartialEq)]
pub enum UiValue {
    Text(String),
    Bool(bool),
    Number(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiEventKind {
    Activated,
    Changed(UiValue),
    Selected(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiEvent {
    pub component_id: String,
    pub action_id: String,
    pub kind: UiEventKind,
}

/// Consumers can supply a real widget implementation for a built-in kind or specific ID.
/// Coordinates are logical window coordinates and the runtime clips to the component bounds.
pub trait DesignWidget: Send + Sync {
    fn render(
        &mut self,
        buf: &mut CommandBuffer,
        rect: Rect,
        ptr: &PointerState,
        palette: &ThemePalette,
    );
    fn pointer_down(
        &mut self,
        _pos: Vec2,
        _button: PointerButton,
        _rect: Rect,
        _ptr: &PointerState,
    ) -> Option<UiEventKind> {
        None
    }
    fn pointer_move(&mut self, _pos: Vec2, _delta: Vec2, _rect: Rect) {}
    fn pointer_up(
        &mut self,
        _pos: Vec2,
        _button: PointerButton,
        _rect: Rect,
    ) -> Option<UiEventKind> {
        None
    }
    /// Release transient gesture state without emitting an activation.
    fn pointer_cancel(&mut self) {}
    fn scroll(&mut self, _delta: Vec2, _pos: Vec2, _rect: Rect) {}
    fn key(&mut self, _key: Key, _modifiers: Modifiers) -> Option<UiEventKind> {
        None
    }
    fn text(&mut self, _text: &str) -> Option<UiEventKind> {
        None
    }
}

type WidgetFactory = Arc<dyn Fn() -> Box<dyn DesignWidget> + Send + Sync>;

/// An extendible per-instance component registry.
#[derive(Default)]
pub struct ComponentRegistry {
    by_kind: HashMap<DesignKind, WidgetFactory>,
    by_id: HashMap<String, WidgetFactory>,
    change_token: u64,
}

impl ComponentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_kind<F>(&mut self, kind: DesignKind, factory: F)
    where
        F: Fn() -> Box<dyn DesignWidget> + Send + Sync + 'static,
    {
        self.by_kind.insert(kind, Arc::new(factory));
        self.change_token = next_change_token();
    }

    pub fn register_id<F>(&mut self, id: impl Into<String>, factory: F)
    where
        F: Fn() -> Box<dyn DesignWidget> + Send + Sync + 'static,
    {
        self.by_id.insert(id.into(), Arc::new(factory));
        self.change_token = next_change_token();
    }

    fn factory(&self, node: &DesignElement) -> Option<&WidgetFactory> {
        self.by_id
            .get(&node.id)
            .or_else(|| self.by_kind.get(&node.kind))
    }
}

/// Constraint rules are separate from the document's saved authored rectangles.
/// An optional rule adapts an element to its actual parent when the window resizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResponsiveRule {
    Absolute,
    /// Keep distances to the chosen edges in document units.
    Anchored {
        left: bool,
        right: bool,
        top: bool,
        bottom: bool,
        min_size: Vec2,
        max_size: Option<Vec2>,
    },
    /// Fill the parent, excluding an inset on all sides.
    Fill {
        inset: f32,
    },
}

enum Instance {
    Custom(Box<dyn DesignWidget>),
    Graph(Box<NodeEditor>),
    Hierarchy(HierarchyTree, f64),
    Assets(AssetBrowser),
    Console(ConsoleView),
    Timeline(Timeline),
    Canvas(CanvasHost, StrokeHistory),
    Markdown(MarkdownView),
    Chat(ChatTranscript),
}

impl Instance {
    fn from_kind(kind: DesignKind, label: &str) -> Option<Self> {
        match kind {
            DesignKind::NodeGraph => {
                let mut editor = NodeEditor::default();
                editor.nodes.clear();
                editor.connections.clear();
                editor.groups.clear();
                Some(Self::Graph(Box::new(editor)))
            }
            DesignKind::Hierarchy => Some(Self::Hierarchy(HierarchyTree::new(), 0.0)),
            DesignKind::AssetBrowser => Some(Self::Assets(AssetBrowser::new())),
            DesignKind::Console => Some(Self::Console(ConsoleView::new())),
            DesignKind::Timeline => Some(Self::Timeline(Timeline::default())),
            DesignKind::Viewport => {
                Some(Self::Canvas(CanvasHost::new_2d(), StrokeHistory::new(64)))
            }
            DesignKind::Markdown => Some(Self::Markdown(MarkdownView::new(label))),
            DesignKind::ChatTranscript => Some(Self::Chat(ChatTranscript::new())),
            _ => None,
        }
    }

    fn render(
        &mut self,
        buf: &mut CommandBuffer,
        rect: Rect,
        ptr: &PointerState,
        pal: &ThemePalette,
    ) {
        match self {
            Self::Custom(w) => w.render(buf, rect, ptr, pal),
            Self::Graph(w) => w.render(buf, rect, pal),
            Self::Hierarchy(w, offset) => w.render_scrolled(buf, rect, pal, *offset),
            Self::Assets(w) => w.render(buf, rect, ptr, pal),
            Self::Console(w) => w.render(buf, rect, pal),
            Self::Timeline(w) => w.render(buf, rect, pal),
            Self::Canvas(w, _) => w.render(buf, rect, pal),
            Self::Markdown(w) => w.render(buf, rect, pal),
            Self::Chat(w) => w.render(buf, rect, pal),
        }
    }

    fn down(
        &mut self,
        pos: Vec2,
        button: PointerButton,
        rect: Rect,
        ptr: &PointerState,
    ) -> Option<UiEventKind> {
        match self {
            Self::Custom(w) => w.pointer_down(pos, button, rect, ptr),
            Self::Graph(w) => {
                w.handle_mouse_down(pos, button, rect);
                None
            }
            Self::Hierarchy(w, offset) => w
                .handle_mouse_down_scrolled(pos, button, rect, ptr, *offset)
                .map(|v| UiEventKind::Selected(format!("{v:?}"))),
            Self::Assets(w) => w
                .handle_mouse_down(pos, button, rect)
                .map(UiEventKind::Selected),
            Self::Canvas(w, _) => {
                w.handle_mouse_down(pos, button, rect);
                None
            }
            Self::Timeline(w) if button == PointerButton::Primary => {
                if pos.y <= rect.min.y + 28.0 {
                    let value = ((pos.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
                    w.scrub_to((value * w.total_frames as f32) as u32);
                    Some(UiEventKind::Changed(UiValue::Number(
                        w.current_frame as f32,
                    )))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn moving(&mut self, pos: Vec2, delta: Vec2, rect: Rect, button: PointerButton) {
        match self {
            Self::Custom(w) => w.pointer_move(pos, delta, rect),
            Self::Graph(w) => w.handle_mouse_move(pos, delta, rect),
            Self::Canvas(w, _) => {
                let ptr = PointerState {
                    primary_down: button == PointerButton::Primary,
                    secondary_down: button == PointerButton::Secondary,
                    middle_down: button == PointerButton::Middle,
                    ..PointerState::default()
                };
                w.handle_mouse_move(pos, delta, rect, &ptr);
            }
            _ => {}
        }
    }

    fn up(&mut self, pos: Vec2, button: PointerButton, rect: Rect) -> Option<UiEventKind> {
        match self {
            Self::Custom(w) => w.pointer_up(pos, button, rect),
            Self::Graph(w) => {
                w.handle_mouse_up(pos, button, rect);
                None
            }
            Self::Canvas(w, history) => {
                w.handle_mouse_up_with_history(pos, button, history);
                None
            }
            _ => None,
        }
    }

    fn cancel_pointer(&mut self) {
        match self {
            Self::Custom(w) => w.pointer_cancel(),
            Self::Graph(w) => w.cancel_pointer(),
            Self::Canvas(w, _) => w.cancel_pointer(),
            _ => {}
        }
    }

    fn wheel(&mut self, delta: Vec2, pos: Vec2, rect: Rect) {
        match self {
            Self::Custom(w) => w.scroll(delta, pos, rect),
            Self::Graph(w) => w.handle_scroll(delta, pos, rect),
            Self::Canvas(w, _) => {
                w.handle_scroll(delta, pos, rect);
            }
            Self::Hierarchy(w, offset) => {
                let rows = w.row_geometry(rect, *offset);
                let step = if delta.y.is_finite() {
                    -delta.y as f64 * 30.0
                } else {
                    0.0
                };
                *offset = (rows.offset + step).clamp(0.0, rows.max_scroll());
            }
            Self::Assets(w) => w.scroll_by(-delta.y * 28.0, rect),
            Self::Console(w) => w.scroll_by(-delta.y * 20.0, rect),
            Self::Markdown(w) => {
                w.scroll_y = (w.scroll_y - delta.y * 20.0).max(0.0);
            }
            Self::Chat(w) => {
                w.scroll_y = (w.scroll_y - delta.y * 20.0).max(0.0);
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) -> Option<UiEventKind> {
        match self {
            Self::Custom(w) => w.key(key, modifiers),
            Self::Graph(w) => {
                w.handle_key_down(key);
                None
            }
            _ => None,
        }
    }

    fn text(&mut self, text: &str) -> Option<UiEventKind> {
        match self {
            Self::Custom(w) => w.text(text),
            _ => None,
        }
    }
}

// Exact layout inputs, separate from presentation and application state. The public
// document and rule maps can be edited directly, so a revision counter alone
// would not be sufficient to detect all geometry changes.
#[derive(Debug, PartialEq)]
struct LayoutInput {
    id: String,
    parent: Option<String>,
    authored: Rect,
    placement: Option<DesignPlacement>,
    responsive: Option<ResponsiveRule>,
}

impl LayoutInput {
    fn matches(
        &self,
        node: &DesignElement,
        doc: &DesignDocument,
        rules: &HashMap<String, ResponsiveRule>,
    ) -> bool {
        self.id == node.id
            && self.parent == node.parent
            && self.authored == node.bounds
            && self.placement == doc.layout_rules.get(&node.id).copied()
            && self.responsive == rules.get(&node.id).copied()
    }
}

/// A live runtime for designer-generated documents. No model runtime or app backend is embedded.
pub struct DesignRuntime {
    pub registry: ComponentRegistry,
    pub values: HashMap<String, UiValue>,
    /// component stable ID -> external state key
    pub bindings: HashMap<String, String>,
    /// component stable ID -> external action ID
    pub actions: HashMap<String, String>,
    pub responsive: HashMap<String, ResponsiveRule>,
    pub focused: Option<String>,
    instances: HashMap<String, (DesignKind, Instance)>,
    text_inputs: HashMap<String, TextEditBuffer>,
    // Stable lifecycle index; rebuilt only when IDs, kinds or visibility change.
    sync_nodes: HashMap<String, (DesignKind, bool)>,
    active_factories: HashMap<String, WidgetFactory>,
    composition: Option<(String, String)>,
    pressed: Option<String>,
    pressed_button: Option<PointerButton>,
    events: Vec<UiEvent>,
    // Logical document-sized layout plus optional rule overrides.
    computed: HashMap<String, Rect>,
    layout_inputs: Vec<LayoutInput>,
    layout_parents: Vec<Option<usize>>,
    layout_children: ui_core::FlatAdjacency,
    layout_order: Vec<usize>,
    layout_rank: Vec<usize>,
    layout_unique_ids: bool,
    prepared_visible: Vec<usize>,
    layout_dirty: Vec<bool>,
    layout_queue: Vec<usize>,
    last_layout_nodes: usize,
    layout_document_size: Option<Vec2>,
    prepared_token: Option<(u64, u64)>,
    prepared_responsive: HashMap<String, ResponsiveRule>,
    bounds: Rect,
    root_scale: Vec2,
}

impl Default for DesignRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl DesignRuntime {
    pub fn new() -> Self {
        Self {
            registry: ComponentRegistry::new(),
            values: HashMap::new(),
            bindings: HashMap::new(),
            actions: HashMap::new(),
            responsive: HashMap::new(),
            focused: None,
            instances: HashMap::new(),
            text_inputs: HashMap::new(),
            sync_nodes: HashMap::new(),
            active_factories: HashMap::new(),
            composition: None,
            pressed: None,
            pressed_button: None,
            events: Vec::new(),
            computed: HashMap::new(),
            layout_inputs: Vec::new(),
            layout_parents: Vec::new(),
            layout_children: Default::default(),
            layout_order: Vec::new(),
            layout_rank: Vec::new(),
            layout_unique_ids: true,
            prepared_visible: Vec::new(),
            layout_dirty: Vec::new(),
            layout_queue: Vec::new(),
            last_layout_nodes: 0,
            layout_document_size: None,
            prepared_token: None,
            prepared_responsive: HashMap::new(),
            bounds: Rect::from_min_size(Vec2::ZERO, Vec2::new(1200.0, 760.0)),
            root_scale: Vec2::new(1.0, 1.0),
        }
    }

    pub fn bind(&mut self, component_id: impl Into<String>, key: impl Into<String>) {
        self.bindings.insert(component_id.into(), key.into());
    }

    pub fn bind_action(&mut self, component_id: impl Into<String>, action_id: impl Into<String>) {
        self.actions.insert(component_id.into(), action_id.into());
    }

    fn state_key<'a>(&'a self, id: &'a str) -> &'a str {
        self.bindings.get(id).map(String::as_str).unwrap_or(id)
    }

    pub fn set(&mut self, key: impl Into<String>, value: UiValue) {
        self.values.insert(key.into(), value);
    }

    pub fn get(&self, key: &str) -> Option<&UiValue> {
        self.values.get(key)
    }
    pub fn take_events(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.events)
    }

    /// Drain in FIFO order, retaining the runtime's event queue allocation.
    pub fn drain_events_into(&mut self, output: &mut Vec<UiEvent>) {
        output.append(&mut self.events);
    }

    /// Change focus and discard composition belonging to the old field.
    pub fn set_focus(&mut self, id: Option<&str>) {
        if self.focused.as_deref() != id {
            self.composition = None;
            self.focused = id.map(str::to_owned);
        }
    }

    /// Cancel capture without dispatching a synthetic activation.
    pub fn cancel_pointer(&mut self) {
        if let Some(id) = self.pressed.take() {
            if let Some((_, instance)) = self.instances.get_mut(&id) {
                instance.cancel_pointer();
            }
        }
        self.pressed_button = None;
    }

    /// Deterministic, ID-addressed interface operation for agents and tests.
    /// Application permission checks still apply when consuming the emitted action.
    pub fn activate(&mut self, doc: &DesignDocument, id: &str) -> Result<(), String> {
        let node = doc.find(id).ok_or("unknown component ID")?;
        if !node.visible {
            return Err("component is hidden".into());
        }
        match node.kind {
            DesignKind::Button | DesignKind::TextInput => {
                self.emit(id, UiEventKind::Activated);
                Ok(())
            }
            DesignKind::Toggle => {
                let key = self.state_key(id).to_owned();
                let checked = !matches!(self.values.get(&key), Some(UiValue::Bool(true)));
                self.values.insert(key, UiValue::Bool(checked));
                self.emit(id, UiEventKind::Changed(UiValue::Bool(checked)));
                Ok(())
            }
            _ => Err("component is not an activatable control".into()),
        }
    }

    /// Set input through the same state/event channel as human typing.
    pub fn set_text_by_id(
        &mut self,
        doc: &DesignDocument,
        id: &str,
        text: &str,
    ) -> Result<(), String> {
        let node = doc.find(id).ok_or("unknown component ID")?;
        if !node.visible || node.kind != DesignKind::TextInput {
            return Err("component is not a visible text field".into());
        }
        let key = self.state_key(id).to_owned();
        self.text_inputs
            .entry(id.to_owned())
            .or_insert_with(|| TextEditBuffer::new(""))
            .set_text(text);
        let value = UiValue::Text(text.to_owned());
        self.values.insert(key, value.clone());
        self.emit(id, UiEventKind::Changed(value));
        Ok(())
    }

    /// Return mutable real widgets for data population by consuming applications.
    pub fn graph(&mut self, id: &str) -> Option<&mut NodeEditor> {
        match self.instances.get_mut(id) {
            Some((_, Instance::Graph(graph))) => Some(graph),
            _ => None,
        }
    }

    pub fn hierarchy(&mut self, id: &str) -> Option<&mut HierarchyTree> {
        match self.instances.get_mut(id) {
            Some((_, Instance::Hierarchy(tree, _))) => Some(tree),
            _ => None,
        }
    }

    pub fn assets(&mut self, id: &str) -> Option<&mut AssetBrowser> {
        match self.instances.get_mut(id) {
            Some((_, Instance::Assets(browser))) => Some(browser),
            _ => None,
        }
    }

    pub fn chat(&mut self, id: &str) -> Option<&mut ChatTranscript> {
        match self.instances.get_mut(id) {
            Some((_, Instance::Chat(chat))) => Some(chat),
            _ => None,
        }
    }

    pub fn markdown(&mut self, id: &str) -> Option<&mut MarkdownView> {
        match self.instances.get_mut(id) {
            Some((_, Instance::Markdown(markdown))) => Some(markdown),
            _ => None,
        }
    }

    /// Clear local brush history before replacing or externally restructuring the canvas.
    pub fn clear_canvas_history(&mut self, id: &str) {
        if let Some((_, Instance::Canvas(_, history))) = self.instances.get_mut(id) {
            history.clear();
        }
    }

    pub fn canvas(&mut self, id: &str) -> Option<&mut CanvasHost> {
        match self.instances.get_mut(id) {
            Some((_, Instance::Canvas(canvas, _))) => Some(canvas),
            _ => None,
        }
    }

    pub fn sync(&mut self, doc: &DesignDocument) {
        self.prepared_token = None;
        // Explicit consumer bindings take precedence; document defaults are applied once.
        for (id, key) in &doc.state_bindings {
            if !self.bindings.contains_key(id) {
                self.bindings.insert(id.clone(), key.clone());
            }
        }
        for (id, action) in &doc.action_bindings {
            if !self.actions.contains_key(id) {
                self.actions.insert(id.clone(), action.clone());
            }
        }
        let changed = self.sync_nodes.len() != doc.elements.len()
            || doc
                .elements
                .iter()
                .any(|n| self.sync_nodes.get(&n.id) != Some(&(n.kind, n.visible)));
        if changed {
            // Release stale focus/capture before replacing the previous lifecycle index.
            let valid = |id: &str| {
                doc.find(id).is_some_and(|n| {
                    n.visible
                        && self
                            .sync_nodes
                            .get(id)
                            .is_none_or(|(kind, _)| *kind == n.kind)
                })
            };
            let clear_focus = self.focused.as_deref().is_some_and(|id| !valid(id));
            let clear_capture = self.pressed.as_deref().is_some_and(|id| !valid(id));
            if clear_focus {
                self.set_focus(None);
            }
            if clear_capture {
                self.cancel_pointer();
            }
            self.sync_nodes.clear();
            self.sync_nodes.extend(
                doc.elements
                    .iter()
                    .map(|n| (n.id.clone(), (n.kind, n.visible))),
            );
            let nodes = &self.sync_nodes;
            self.instances
                .retain(|id, (kind, _)| nodes.get(id).is_some_and(|(k, _)| k == kind));
            self.active_factories
                .retain(|id, _| self.instances.contains_key(id));
            self.text_inputs.retain(|id, _| {
                nodes
                    .get(id)
                    .is_some_and(|(k, _)| *k == DesignKind::TextInput)
            });
        }
        for node in &doc.elements {
            let factory = self.registry.factory(node);
            let same_factory = match (self.active_factories.get(&node.id), factory) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if !same_factory {
                // A late registration or replacement must take effect, without
                // recreating unrelated widget instances and losing their state.
                let factory = factory.cloned();
                if self.pressed.as_deref() == Some(node.id.as_str()) {
                    self.cancel_pointer();
                }
                self.instances.remove(&node.id);
                self.active_factories.remove(&node.id);
                if let Some(factory) = factory {
                    self.instances
                        .insert(node.id.clone(), (node.kind, Instance::Custom(factory())));
                    self.active_factories.insert(node.id.clone(), factory);
                }
            }
            if !self.instances.contains_key(&node.id) {
                if let Some(value) = Instance::from_kind(node.kind, &node.label) {
                    self.instances.insert(node.id.clone(), (node.kind, value));
                }
            }
            if node.kind == DesignKind::TextInput && !self.text_inputs.contains_key(&node.id) {
                self.text_inputs
                    .insert(node.id.clone(), TextEditBuffer::new(""));
            }
        }
    }

    /// Recompute real component bounds. Layout rules use document coordinates and
    /// preserve parent-relative positioning. The root scales to its assigned window.
    pub fn relayout(&mut self, doc: &DesignDocument, bounds: Rect) {
        self.prepared_token = None;
        let document_size = Vec2::new(doc.width, doc.height);
        let topology_changed = self.layout_inputs.len() != doc.elements.len()
            || self
                .layout_inputs
                .iter()
                .zip(&doc.elements)
                .any(|(input, node)| input.id != node.id || input.parent != node.parent);
        let all = topology_changed
            || self.bounds != bounds
            || self.layout_document_size != Some(document_size);
        self.last_layout_nodes = 0;
        self.layout_dirty.clear();
        self.layout_dirty.resize(doc.elements.len(), all);
        self.layout_queue.clear();
        for (i, node) in doc.elements.iter().enumerate() {
            if all
                || !self
                    .layout_inputs
                    .get(i)
                    .is_some_and(|input| input.matches(node, doc, &self.responsive))
            {
                self.layout_dirty[i] = true;
                self.layout_queue.push(i);
            }
        }
        if !all && self.layout_queue.is_empty() {
            return;
        }
        self.bounds = bounds;
        self.layout_document_size = Some(document_size);
        self.layout_inputs.truncate(doc.elements.len());
        for &i in &self.layout_queue {
            let node = &doc.elements[i];
            let placement = doc.layout_rules.get(&node.id).copied();
            let responsive = self.responsive.get(&node.id).copied();
            if let Some(input) = self.layout_inputs.get_mut(i) {
                if input.id != node.id {
                    input.id.clone_from(&node.id);
                }
                if input.parent != node.parent {
                    input.parent.clone_from(&node.parent);
                }
                input.authored = node.bounds;
                input.placement = placement;
                input.responsive = responsive;
            } else {
                self.layout_inputs.push(LayoutInput {
                    id: node.id.clone(),
                    parent: node.parent.clone(),
                    authored: node.bounds,
                    placement,
                    responsive,
                });
            }
        }
        if topology_changed {
            // Flat parent/child topology. Invalid parents, duplicate IDs and
            // cycles are excluded from the reachable layout forest.
            let mut ids = HashMap::with_capacity(doc.elements.len());
            for (i, node) in doc.elements.iter().enumerate() {
                ids.entry(node.id.as_str()).or_insert(i);
            }
            self.layout_unique_ids = ids.len() == doc.elements.len();
            self.layout_parents.clear();
            self.layout_order.clear();
            for (i, node) in doc.elements.iter().enumerate() {
                if ids.get(node.id.as_str()) != Some(&i) {
                    self.layout_parents.push(None);
                    continue;
                }
                let parent = node.parent.as_deref().and_then(|id| ids.get(id).copied());
                self.layout_parents.push(parent);
                if node.parent.is_none() {
                    self.layout_order.push(i);
                }
            }
            self.layout_children.rebuild(
                doc.elements.len(),
                self.layout_parents
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.map(|p| (p, i))),
            );
            let mut head = 0;
            while head < self.layout_order.len() {
                let i = self.layout_order[head];
                head += 1;
                self.layout_order
                    .extend_from_slice(self.layout_children.neighbors(i));
            }
            self.layout_rank.clear();
            self.layout_rank.resize(doc.elements.len(), usize::MAX);
            for (rank, &i) in self.layout_order.iter().enumerate() {
                self.layout_rank[i] = rank;
            }
        }
        if all {
            self.computed.clear();
        } else {
            // Propagate only from changed roots. Each descendant is marked once.
            let mut head = 0;
            while head < self.layout_queue.len() {
                let i = self.layout_queue[head];
                head += 1;
                for &child in self.layout_children.neighbors(i) {
                    if !self.layout_dirty[child] {
                        self.layout_dirty[child] = true;
                        self.layout_queue.push(child);
                    }
                }
            }
        }
        let scale = (bounds.width() / doc.width.max(1.0))
            .min(bounds.height() / doc.height.max(1.0))
            .max(0.01);
        self.root_scale = Vec2::splat(scale);
        if all {
            self.layout_queue.clear();
            self.layout_queue.extend_from_slice(&self.layout_order);
        } else {
            self.layout_queue
                .retain(|&i| self.layout_rank[i] != usize::MAX);
            self.layout_queue
                .sort_unstable_by_key(|&i| self.layout_rank[i]);
        }
        self.recompute_layout_queue(doc, document_size);
    }

    fn recompute_layout_queue(&mut self, doc: &DesignDocument, document_size: Vec2) {
        self.last_layout_nodes = 0;
        for position in 0..self.layout_queue.len() {
            let i = self.layout_queue[position];
            let node = &doc.elements[i];
            let (parent, authored_parent) = if let Some(p) = self.layout_parents[i] {
                let parent = &doc.elements[p];
                let Some(rect) = self.computed.get(&parent.id).copied() else {
                    continue;
                };
                (rect, parent.bounds.size())
            } else {
                (self.bounds, document_size)
            };
            let rect = self.resolve_bounds(doc, node, parent, authored_parent);
            if let Some(existing) = self.computed.get_mut(&node.id) {
                *existing = rect;
            } else {
                self.computed.insert(node.id.clone(), rect);
            }
            self.last_layout_nodes += 1;
        }
    }

    /// Number of components whose bounds were recomputed during the last layout.
    pub fn last_layout_nodes(&self) -> usize {
        self.last_layout_nodes
    }

    fn resolve_bounds(
        &self,
        doc: &DesignDocument,
        node: &DesignElement,
        parent: Rect,
        authored_parent: Vec2,
    ) -> Rect {
        let id = node.id.as_str();
        let authored = node.bounds;
        let scaled = Vec2::new(
            authored.width() * self.root_scale.x,
            authored.height() * self.root_scale.y,
        );
        let parent_authored_size = Vec2::new(
            authored_parent.x * self.root_scale.x,
            authored_parent.y * self.root_scale.y,
        );
        let size_delta = parent.size() - parent_authored_size;
        let mut pos = parent.min
            + Vec2::new(
                authored.min.x * self.root_scale.x,
                authored.min.y * self.root_scale.y,
            );
        let mut size = scaled;
        let placement = self
            .responsive
            .get(id)
            .copied()
            .or_else(|| {
                doc.layout_rules.get(id).map(|p| match p {
                    DesignPlacement::Absolute => ResponsiveRule::Absolute,
                    DesignPlacement::Fill => ResponsiveRule::Fill { inset: 0.0 },
                    other => {
                        let (left, right, top, bottom) = match other {
                            DesignPlacement::StretchX => (true, true, true, false),
                            DesignPlacement::StretchY => (true, false, true, true),
                            DesignPlacement::StretchBoth => (true, true, true, true),
                            DesignPlacement::Right => (false, true, true, false),
                            DesignPlacement::Bottom => (true, false, false, true),
                            DesignPlacement::BottomRight => (false, true, false, true),
                            _ => (true, false, true, false),
                        };
                        ResponsiveRule::Anchored {
                            left,
                            right,
                            top,
                            bottom,
                            min_size: Vec2::splat(1.0),
                            max_size: None,
                        }
                    }
                })
            })
            .unwrap_or(ResponsiveRule::Absolute);
        match placement {
            ResponsiveRule::Absolute => {}
            ResponsiveRule::Fill { inset } => {
                let inset = inset.max(0.0);
                let scaled = Vec2::new(inset * self.root_scale.x, inset * self.root_scale.y);
                pos = parent.min + scaled;
                size = Vec2::new(
                    (parent.width() - scaled.x * 2.0).max(1.0),
                    (parent.height() - scaled.y * 2.0).max(1.0),
                );
            }
            ResponsiveRule::Anchored {
                left,
                right,
                top,
                bottom,
                min_size,
                max_size,
            } => {
                if left && right {
                    size.x += size_delta.x;
                } else if right {
                    pos.x += size_delta.x;
                }
                if top && bottom {
                    size.y += size_delta.y;
                } else if bottom {
                    pos.y += size_delta.y;
                }
                size.x = size.x.max(min_size.x * self.root_scale.x).max(1.0);
                size.y = size.y.max(min_size.y * self.root_scale.y).max(1.0);
                if let Some(max) = max_size {
                    size.x = size.x.min(max.x.max(min_size.x) * self.root_scale.x);
                    size.y = size.y.min(max.y.max(min_size.y) * self.root_scale.y);
                }
            }
        }
        Rect::from_min_size(pos, size)
    }

    pub fn component_bounds(&self, id: &str) -> Option<Rect> {
        self.computed.get(id).copied()
    }

    /// Render actual registered widgets and standard interactive controls, not Designer mock shapes.
    pub fn render(
        &mut self,
        doc: &DesignDocument,
        buf: &mut CommandBuffer,
        bounds: Rect,
        ptr: &PointerState,
        pal: &ThemePalette,
    ) {
        self.sync(doc);
        self.relayout(doc, bounds);
        self.refresh_visible(doc, bounds);
        self.render_prepared(doc, buf, bounds, ptr, pal);
    }

    /// Skip lifecycle and geometry scans for an unchanged managed document.
    /// Call invalidate_document_cache() after directly clearing public runtime bindings.
    pub fn render_versioned(
        &mut self,
        doc: &VersionedDesignDocument,
        buf: &mut CommandBuffer,
        bounds: Rect,
        ptr: &PointerState,
        pal: &ThemePalette,
    ) {
        let token = (doc.token(), self.registry.change_token);
        if self.prepared_token != Some(token)
            || self.bounds != bounds
            || self.prepared_responsive != self.responsive
        {
            let targeted = doc.geometry_edit().filter(|&(previous, _)| {
                self.prepared_token == Some((previous, self.registry.change_token))
                    && self.bounds == bounds
                    && self.prepared_responsive == self.responsive
                    && self.layout_unique_ids
            });
            if let Some((_, index)) = targeted {
                self.relayout_geometry_edit(doc.document(), index);
            } else {
                self.sync(doc.document());
                self.relayout(doc.document(), bounds);
                self.prepared_responsive.clone_from(&self.responsive);
                self.refresh_visible(doc.document(), bounds);
            }
            self.prepared_token = Some(token);
        }
        self.render_prepared(doc.document(), buf, bounds, ptr, pal);
    }

    fn relayout_geometry_edit(&mut self, doc: &DesignDocument, index: usize) {
        self.layout_inputs[index].authored = doc.elements[index].bounds;
        self.layout_queue.clear();
        self.last_layout_nodes = 0;
        if self.layout_rank[index] == usize::MAX {
            return;
        }
        self.layout_queue.push(index);
        let mut head = 0;
        while head < self.layout_queue.len() {
            let i = self.layout_queue[head];
            head += 1;
            self.layout_queue
                .extend_from_slice(self.layout_children.neighbors(i));
        }
        self.recompute_layout_queue(doc, Vec2::new(doc.width, doc.height));
        for &i in &self.layout_queue {
            let node = &doc.elements[i];
            let visible = node.visible
                && self
                    .computed
                    .get(&node.id)
                    .is_some_and(|r| r.intersects(self.bounds));
            match (visible, self.prepared_visible.binary_search(&i)) {
                (true, Err(at)) => self.prepared_visible.insert(at, i),
                (false, Ok(at)) => {
                    self.prepared_visible.remove(at);
                }
                _ => {}
            }
        }
    }

    pub fn invalidate_document_cache(&mut self) {
        self.prepared_token = None;
    }

    fn refresh_visible(&mut self, doc: &DesignDocument, bounds: Rect) {
        self.prepared_visible.clear();
        self.prepared_visible
            .extend(doc.elements.iter().enumerate().filter_map(|(i, node)| {
                (node.visible
                    && self
                        .computed
                        .get(&node.id)
                        .is_some_and(|r| r.intersects(bounds)))
                .then_some(i)
            }));
    }

    fn render_prepared(
        &mut self,
        doc: &DesignDocument,
        buf: &mut CommandBuffer,
        bounds: Rect,
        ptr: &PointerState,
        pal: &ThemePalette,
    ) {
        buf.push(DrawCommand::ClipPush { rect: bounds });
        for position in 0..self.prepared_visible.len() {
            let node = &doc.elements[self.prepared_visible[position]];
            let Some(rect) = self.component_bounds(&node.id) else {
                continue;
            };
            buf.push(DrawCommand::ClipPush { rect });
            if let Some((_, instance)) = self.instances.get_mut(&node.id) {
                instance.render(buf, rect, ptr, pal);
            } else {
                let value = self.values.get(
                    self.bindings
                        .get(&node.id)
                        .map(String::as_str)
                        .unwrap_or(&node.id),
                );
                match node.kind {
                    DesignKind::Button => render_button(
                        buf,
                        rect,
                        &node.label,
                        ButtonStyle::Secondary,
                        rect.contains(ptr.position),
                        pal,
                    ),
                    DesignKind::Toggle => render_toggle(
                        buf,
                        matches!(value, Some(UiValue::Bool(true))),
                        rect.contains(ptr.position),
                        &node.label,
                        rect,
                        pal,
                    ),
                    DesignKind::TextInput => {
                        let mut shown = match value {
                            Some(UiValue::Text(s)) => s.clone(),
                            _ => String::new(),
                        };
                        if let Some((id, composing)) = &self.composition {
                            if id == &node.id {
                                shown.push_str(composing);
                            }
                        }
                        render_text_input(
                            buf,
                            &shown,
                            &node.label,
                            rect,
                            self.focused.as_deref() == Some(node.id.as_str()),
                            rect.contains(ptr.position),
                            pal,
                        );
                    }
                    DesignKind::Label => {
                        let label = match value {
                            Some(UiValue::Text(v)) => v.clone(),
                            Some(UiValue::Number(v)) => format!("{v}"),
                            Some(UiValue::Bool(v)) => v.to_string(),
                            _ => node.label.clone(),
                        };
                        buf.push(DrawCommand::Text {
                            text: label,
                            pos: rect.min + Vec2::new(8.0, 7.0),
                            size: 13.0,
                            color: node.foreground,
                            strong: false,
                        });
                    }
                    _ => {
                        buf.push(DrawCommand::Rect {
                            rect,
                            fill: node.background,
                            radius: CornerRadius::same(3.0),
                            stroke: Stroke::new(1.0, pal.border),
                        });
                        buf.push_text(
                            &node.label,
                            rect.min + Vec2::new(8.0, 7.0),
                            12.0,
                            node.foreground,
                            true,
                        );
                    }
                }
            }
            buf.push(DrawCommand::ClipPop);
        }
        buf.push(DrawCommand::ClipPop);
    }

    /// Topmost focusable component; nearest children take precedence when nested.
    fn hit<'a>(&self, doc: &'a DesignDocument, pos: Vec2) -> Option<&'a DesignElement> {
        doc.elements.iter().rev().find(|node| {
            node.visible
                && self
                    .component_bounds(&node.id)
                    .is_some_and(|r| r.contains(pos))
        })
    }

    fn emit(&mut self, id: &str, kind: UiEventKind) {
        let action_id = self.actions.get(id).cloned().unwrap_or_else(|| id.into());
        self.events.push(UiEvent {
            component_id: id.into(),
            action_id,
            kind,
        });
    }

    pub fn pointer_down(
        &mut self,
        doc: &DesignDocument,
        pos: Vec2,
        button: PointerButton,
        ptr: &PointerState,
    ) -> bool {
        // One active capture at a time; other button transitions cannot steal it.
        if self.pressed.is_some() {
            return false;
        }
        let Some(node) = self.hit(doc, pos) else {
            self.set_focus(None);
            return false;
        };
        let id = node.id.clone();
        let rect = self.component_bounds(&id).unwrap();
        self.set_focus(Some(&id));
        self.pressed = Some(id.clone());
        self.pressed_button = Some(button);
        if let Some((_, instance)) = self.instances.get_mut(&id) {
            if let Some(event) = instance.down(pos, button, rect, ptr) {
                self.emit(&id, event);
            }
        }
        true
    }

    pub fn pointer_move(&mut self, pos: Vec2, delta: Vec2) {
        if let (Some(id), Some(button)) = (self.pressed.as_deref(), self.pressed_button) {
            if let (Some(rect), Some((_, instance))) =
                (self.computed.get(id).copied(), self.instances.get_mut(id))
            {
                instance.moving(pos, delta, rect, button);
            }
        }
    }

    pub fn pointer_up(&mut self, doc: &DesignDocument, pos: Vec2, button: PointerButton) -> bool {
        if self.pressed_button != Some(button) {
            return false;
        }
        self.pressed_button = None;
        let Some(id) = self.pressed.take() else {
            return false;
        };
        if !doc.find(&id).is_some_and(|n| n.visible) {
            if let Some((_, instance)) = self.instances.get_mut(&id) {
                instance.cancel_pointer();
            }
            return false;
        }
        let Some(rect) = self.component_bounds(&id) else {
            return false;
        };
        if let Some((_, instance)) = self.instances.get_mut(&id) {
            if let Some(event) = instance.up(pos, button, rect) {
                self.emit(&id, event);
            }
        } else if button == PointerButton::Primary && rect.contains(pos) {
            match doc.find(&id).map(|n| n.kind) {
                Some(DesignKind::Button) => self.emit(&id, UiEventKind::Activated),
                Some(DesignKind::Toggle) => {
                    let key = self.state_key(&id).to_owned();
                    let state = !matches!(self.values.get(&key), Some(UiValue::Bool(true)));
                    self.values.insert(key, UiValue::Bool(state));
                    self.emit(&id, UiEventKind::Changed(UiValue::Bool(state)));
                }
                _ => {}
            }
        }
        true
    }

    pub fn scroll(&mut self, doc: &DesignDocument, delta: Vec2, pos: Vec2) -> bool {
        let Some(id) = self.hit(doc, pos).map(|n| n.id.as_str()) else {
            return false;
        };
        if let (Some(rect), Some((_, instance))) =
            (self.computed.get(id).copied(), self.instances.get_mut(id))
        {
            instance.wheel(delta, pos, rect);
            return true;
        }
        false
    }

    pub fn key_down(&mut self, doc: &DesignDocument, key: Key, modifiers: Modifiers) -> bool {
        if key == Key::Tab {
            let controls = doc.elements.iter().filter(|n| {
                n.visible
                    && matches!(
                        n.kind,
                        DesignKind::Button | DesignKind::Toggle | DesignKind::TextInput
                    )
            });
            let focused = self.focused.as_deref();
            let next = if modifiers.shift {
                let mut iter = controls.rev();
                let first = iter.next();
                if first.is_some_and(|n| Some(n.id.as_str()) == focused) {
                    iter.next().or(first)
                } else {
                    iter.skip_while(|n| Some(n.id.as_str()) != focused)
                        .nth(1)
                        .or(first)
                }
            } else {
                let mut iter = controls;
                let first = iter.next();
                if first.is_some_and(|n| Some(n.id.as_str()) == focused) {
                    iter.next().or(first)
                } else {
                    iter.skip_while(|n| Some(n.id.as_str()) != focused)
                        .nth(1)
                        .or(first)
                }
            };
            let Some(next) = next else {
                return false;
            };
            self.set_focus(Some(&next.id));
            return true;
        }
        let Some(id) = self.focused.clone() else {
            return false;
        };
        if !doc.find(&id).is_some_and(|n| n.visible) {
            self.set_focus(None);
            return false;
        }
        if let Some((_, instance)) = self.instances.get_mut(&id) {
            if let Instance::Canvas(canvas, history) = instance {
                if history.handle_key_down(canvas, key.clone(), modifiers) {
                    return true;
                }
            }
            if let Some(event) = instance.key(key.clone(), modifiers) {
                self.emit(&id, event);
                return true;
            }
        }
        let kind = doc.find(&id).map(|n| n.kind);
        match (kind, &key) {
            (Some(DesignKind::Button), Key::Enter | Key::Space) => {
                self.emit(&id, UiEventKind::Activated)
            }
            (Some(DesignKind::TextInput), Key::Enter) => {
                // Applications can bind Enter to a submit action without embedding
                // any application-specific logic in the framework.
                self.emit(&id, UiEventKind::Activated);
            }
            (Some(DesignKind::Toggle), Key::Enter | Key::Space) => {
                let k = self.state_key(&id).to_owned();
                let checked = !matches!(self.values.get(&k), Some(UiValue::Bool(true)));
                self.values.insert(k, UiValue::Bool(checked));
                self.emit(&id, UiEventKind::Changed(UiValue::Bool(checked)));
            }
            (
                Some(DesignKind::TextInput),
                Key::Backspace | Key::Delete | Key::ArrowLeft | Key::ArrowRight,
            ) => {
                let k = self.state_key(&id).to_owned();
                let initial = match self.values.get(&k) {
                    Some(UiValue::Text(v)) => v.clone(),
                    _ => String::new(),
                };
                let editor = self
                    .text_inputs
                    .entry(id.clone())
                    .or_insert_with(|| TextEditBuffer::new(""));
                if editor.as_str() != initial {
                    editor.set_text(initial);
                }
                // Caret/selection motion is not a content change.
                let revision = editor.revision();
                match key {
                    Key::Backspace => {
                        editor.backspace();
                    }
                    Key::Delete => {
                        editor.delete();
                    }
                    Key::ArrowLeft => editor.move_left(modifiers.shift),
                    Key::ArrowRight => editor.move_right(modifiers.shift),
                    _ => {}
                }
                if editor.revision() != revision {
                    let changed = UiValue::Text(editor.as_str().to_owned());
                    self.values.insert(k, changed.clone());
                    self.emit(&id, UiEventKind::Changed(changed));
                }
            }
            _ => return false,
        }
        true
    }

    pub fn text_input(&mut self, doc: &DesignDocument, text: &str) -> bool {
        let Some(id) = self.focused.clone() else {
            return false;
        };
        if !doc.find(&id).is_some_and(|n| n.visible) {
            self.set_focus(None);
            return false;
        }
        if let Some((_, instance)) = self.instances.get_mut(&id) {
            if let Some(event) = instance.text(text) {
                self.emit(&id, event);
                return true;
            }
        }
        if doc.find(&id).map(|n| n.kind) != Some(DesignKind::TextInput) {
            return false;
        }
        let k = self.state_key(&id).to_owned();
        let initial = match self.values.get(&k) {
            Some(UiValue::Text(v)) => v.clone(),
            _ => String::new(),
        };
        let editor = self
            .text_inputs
            .entry(id.clone())
            .or_insert_with(|| TextEditBuffer::new(""));
        if editor.as_str() != initial {
            editor.set_text(initial);
        }
        editor.insert_str(text);
        let changed = UiValue::Text(editor.as_str().to_owned());
        self.values.insert(k, changed.clone());
        self.emit(&id, UiEventKind::Changed(changed));
        true
    }

    /// IME composition is displayed without committing partial Bengali/other
    /// script input. Only Commit updates state and emits a Changed event.
    pub fn ime(&mut self, doc: &DesignDocument, event: ImeEvent) -> bool {
        let Some(id) = self.focused.clone() else {
            return false;
        };
        if !doc
            .find(&id)
            .is_some_and(|n| n.visible && n.kind == DesignKind::TextInput)
        {
            self.set_focus(None);
            return false;
        }
        match event {
            ImeEvent::Preedit(text, _) => self.composition = Some((id, text)),
            ImeEvent::Commit(text) => {
                self.composition = None;
                return self.text_input(doc, &text);
            }
            ImeEvent::Disabled => self.composition = None,
        }
        true
    }

    /// Semantic, screen-position based component inspection for UI agents.
    pub fn inspect(&self, doc: &DesignDocument) -> Vec<(String, DesignKind, Rect, bool)> {
        doc.elements
            .iter()
            .filter_map(|n| {
                self.component_bounds(&n.id).map(|r| {
                    (
                        n.id.clone(),
                        n.kind,
                        r,
                        self.focused.as_deref() == Some(n.id.as_str()),
                    )
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_core::Vec2;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(Vec2::new(x, y), Vec2::new(w, h))
    }
    #[test]
    fn button_and_bound_toggle_are_real_actions() {
        let mut doc = DesignDocument::new("Test", 800.0, 600.0);
        let button = doc.add(DesignKind::Button, "Run", rect(10.0, 10.0, 100.0, 30.0));
        let toggle = doc.add(DesignKind::Toggle, "Enabled", rect(10.0, 80.0, 120.0, 30.0));
        let mut runtime = DesignRuntime::new();
        runtime.bind_action(&button, "command.run");
        runtime.bind(&toggle, "prefs.enabled");
        runtime.relayout(&doc, rect(0.0, 0.0, 800.0, 600.0));
        let pointer = PointerState::default();
        assert!(runtime.pointer_down(
            &doc,
            Vec2::new(20.0, 20.0),
            PointerButton::Primary,
            &pointer
        ));
        runtime.pointer_up(&doc, Vec2::new(20.0, 20.0), PointerButton::Primary);
        assert_eq!(runtime.take_events()[0].action_id, "command.run");
        runtime.pointer_down(
            &doc,
            Vec2::new(20.0, 90.0),
            PointerButton::Primary,
            &pointer,
        );
        runtime.pointer_up(&doc, Vec2::new(20.0, 90.0), PointerButton::Primary);
        assert_eq!(runtime.get("prefs.enabled"), Some(&UiValue::Bool(true)));
    }

    #[test]
    fn responsive_rule_and_keyboard_text() {
        let mut doc = DesignDocument::new("Test", 800.0, 600.0);
        let id = doc.add(
            DesignKind::TextInput,
            "Prompt",
            rect(50.0, 30.0, 400.0, 30.0),
        );
        let mut rt = DesignRuntime::new();
        rt.responsive.insert(
            id.clone(),
            ResponsiveRule::Anchored {
                left: true,
                right: true,
                top: true,
                bottom: false,
                min_size: Vec2::new(120.0, 30.0),
                max_size: None,
            },
        );
        rt.relayout(&doc, rect(0.0, 0.0, 1000.0, 600.0));
        assert_eq!(rt.component_bounds(&id).unwrap().width(), 600.0);
        rt.focused = Some(id.clone());
        assert!(rt.text_input(&doc, "বাংলা hello"));
        assert_eq!(rt.get(&id), Some(&UiValue::Text("বাংলা hello".into())));
    }
    #[test]
    fn versioned_document_refreshes_after_edit_and_registry_change() {
        let mut doc = VersionedDesignDocument::new(DesignDocument::new("Versioned", 800.0, 600.0));
        let id = doc.edit(|doc| doc.add(DesignKind::Label, "Test", rect(10.0, 10.0, 100.0, 30.0)));
        let mut rt = DesignRuntime::new();
        let mut buf = CommandBuffer::new();
        let bounds = rect(0.0, 0.0, 800.0, 600.0);
        let ptr = PointerState::default();
        let pal = ThemePalette::dark();
        rt.render_versioned(&doc, &mut buf, bounds, &ptr, &pal);
        let old = rt.prepared_token;
        assert!(old.is_some());
        buf.clear();
        rt.render_versioned(&doc, &mut buf, bounds, &ptr, &pal);
        assert_eq!(rt.prepared_token, old);
        doc.edit(|doc| doc.find_mut(&id).unwrap().bounds = rect(50.0, 10.0, 100.0, 30.0));
        rt.render_versioned(&doc, &mut buf, bounds, &ptr, &pal);
        assert_ne!(rt.prepared_token, old);
        assert_eq!(rt.component_bounds(&id).unwrap().min.x, 50.0);
        let previous = rt.prepared_token;
        rt.registry.register_id(&id, || {
            struct Widget;
            impl DesignWidget for Widget {
                fn render(
                    &mut self,
                    _: &mut CommandBuffer,
                    _: Rect,
                    _: &PointerState,
                    _: &ThemePalette,
                ) {
                }
            }
            Box::new(Widget)
        });
        rt.render_versioned(&doc, &mut buf, bounds, &ptr, &pal);
        assert_ne!(rt.prepared_token, previous);
        assert!(rt.instances.contains_key(&id));
    }

    #[test]
    fn layout_cache_tracks_public_geometry_and_rules_but_not_labels() {
        let mut doc = DesignDocument::new("Cache", 800.0, 600.0);
        let parent = doc.add(DesignKind::Panel, "Parent", rect(10.0, 20.0, 400.0, 200.0));
        let child = doc.add(DesignKind::Button, "Child", rect(5.0, 6.0, 100.0, 30.0));
        doc.elements[1].parent = Some(parent.clone());
        let mut rt = DesignRuntime::new();
        let bounds = rect(0.0, 0.0, 800.0, 600.0);
        rt.relayout(&doc, bounds);
        assert_eq!(
            rt.component_bounds(&child),
            Some(rect(15.0, 26.0, 100.0, 30.0))
        );
        assert_eq!(rt.last_layout_nodes(), 2);
        doc.elements[1].label.push_str(" renamed");
        rt.relayout(&doc, bounds);
        assert_eq!(rt.last_layout_nodes(), 0);

        doc.elements[0].bounds = rect(30.0, 40.0, 400.0, 200.0);
        rt.relayout(&doc, bounds);
        assert_eq!(rt.last_layout_nodes(), 2);
        assert_eq!(
            rt.component_bounds(&child),
            Some(rect(35.0, 46.0, 100.0, 30.0))
        );

        doc.layout_rules
            .insert(child.clone(), DesignPlacement::Fill);
        rt.relayout(&doc, bounds);
        assert_eq!(rt.component_bounds(&child), rt.component_bounds(&parent));
        rt.responsive
            .insert(child.clone(), ResponsiveRule::Absolute);
        rt.relayout(&doc, bounds);
        assert_eq!(
            rt.component_bounds(&child),
            Some(rect(35.0, 46.0, 100.0, 30.0))
        );

        // Public reparenting, reordered nodes, and removed parents invalidate.
        doc.elements.swap(0, 1);
        rt.relayout(&doc, bounds);
        assert_eq!(
            rt.component_bounds(&child),
            Some(rect(35.0, 46.0, 100.0, 30.0))
        );
        doc.elements.retain(|node| node.id != parent);
        rt.relayout(&doc, bounds);
        assert!(rt.component_bounds(&parent).is_none());
        assert!(rt.component_bounds(&child).is_none());
    }

    #[test]
    fn runtime_canvas_undo_and_redo_without_action_events() {
        let mut doc = DesignDocument::new("Canvas", 400.0, 300.0);
        let id = doc.add(DesignKind::Viewport, "Paint", rect(0.0, 0.0, 400.0, 300.0));
        let mut rt = DesignRuntime::new();
        rt.sync(&doc);
        rt.relayout(&doc, rect(0.0, 0.0, 400.0, 300.0));
        rt.canvas(&id).unwrap().active_tool = ui_widgets::CanvasTool::Brush;
        let pos = Vec2::new(150.0, 150.0);
        assert!(rt.pointer_down(&doc, pos, PointerButton::Primary, &PointerState::default()));
        assert!(rt.pointer_up(&doc, pos, PointerButton::Primary));
        let count = |rt: &mut DesignRuntime| match &rt.canvas(&id).unwrap().kind {
            ui_widgets::CanvasHostKind::Creative2D { strokes, .. } => strokes.len(),
            _ => 0,
        };
        assert_eq!(count(&mut rt), 1);
        assert!(rt.key_down(&doc, Key::Character('z'), Modifiers::CTRL));
        assert_eq!(count(&mut rt), 0);
        assert!(rt.key_down(&doc, Key::Character('y'), Modifiers::CTRL));
        assert_eq!(count(&mut rt), 1);
        rt.clear_canvas_history(&id);
        assert!(!rt.key_down(&doc, Key::Character('z'), Modifiers::CTRL));
    }

    #[test]
    fn tracked_geometry_updates_visibility_and_falls_back_for_missed_revisions() {
        let mut doc = DesignDocument::new("Tracked", 800.0, 600.0);
        let parent = doc.add(DesignKind::Panel, "Parent", rect(10.0, 10.0, 100.0, 100.0));
        let child = doc.add(DesignKind::Label, "Child", rect(5.0, 5.0, 40.0, 20.0));
        doc.find_mut(&child).unwrap().parent = Some(parent);
        doc.add(DesignKind::Label, "Other", rect(300.0, 10.0, 50.0, 20.0));
        let mut doc = VersionedDesignDocument::new(doc);
        let mut rt = DesignRuntime::new();
        let mut buf = CommandBuffer::new();
        let bounds = rect(0.0, 0.0, 800.0, 600.0);
        let ptr = PointerState::default();
        let pal = ThemePalette::dark();
        rt.render_versioned(&doc, &mut buf, bounds, &ptr, &pal);
        assert_eq!(rt.prepared_visible, vec![0, 1, 2]);
        doc.set_element_bounds(0, rect(900.0, 10.0, 100.0, 100.0));
        rt.render_versioned(&doc, &mut buf, bounds, &ptr, &pal);
        assert_eq!(rt.last_layout_nodes(), 2);
        assert_eq!(rt.prepared_visible, vec![2]);
        doc.set_element_bounds(0, rect(10.0, 10.0, 100.0, 100.0));
        doc.set_element_bounds(2, rect(900.0, 10.0, 50.0, 20.0));
        rt.render_versioned(&doc, &mut buf, bounds, &ptr, &pal);
        assert_eq!(rt.prepared_visible, vec![0, 1]);
        assert_eq!(rt.last_layout_nodes(), 3);
    }

    #[test]
    fn dirty_subtree_matches_fresh_layout_and_skips_unrelated_branches() {
        let mut doc = DesignDocument::new("Forest", 800.0, 600.0);
        let a = doc.add(DesignKind::Panel, "A", rect(10.0, 10.0, 200.0, 200.0));
        let b = doc.add(DesignKind::Panel, "B", rect(300.0, 10.0, 200.0, 200.0));
        let child = doc.add(DesignKind::Label, "Child", rect(5.0, 5.0, 50.0, 20.0));
        doc.find_mut(&child).unwrap().parent = Some(a.clone());
        for _ in 0..1000 {
            let id = doc.add(DesignKind::Label, "Other", rect(0.0, 0.0, 10.0, 10.0));
            doc.find_mut(&id).unwrap().parent = Some(b.clone());
        }
        let bounds = rect(0.0, 0.0, 800.0, 600.0);
        let mut rt = DesignRuntime::new();
        rt.relayout(&doc, bounds);
        assert_eq!(rt.last_layout_nodes(), 1003);
        doc.find_mut(&a).unwrap().bounds = rect(50.0, 50.0, 220.0, 220.0);
        rt.relayout(&doc, bounds);
        assert_eq!(rt.last_layout_nodes(), 2);
        let mut fresh = DesignRuntime::new();
        fresh.relayout(&doc, bounds);
        assert_eq!(rt.computed, fresh.computed);
        doc.find_mut(&a).unwrap().parent = Some(child.clone());
        rt.relayout(&doc, bounds);
        assert!(rt.component_bounds(&a).is_none());
        assert!(rt.component_bounds(&child).is_none());
        assert!(rt.component_bounds(&b).is_some());
    }

    #[test]
    fn layout_cache_invalidates_on_document_and_window_resize() {
        let mut doc = DesignDocument::new("Resize", 800.0, 600.0);
        let id = doc.add(DesignKind::Label, "Label", rect(10.0, 20.0, 100.0, 30.0));
        let mut rt = DesignRuntime::new();
        rt.relayout(&doc, rect(0.0, 0.0, 800.0, 600.0));
        assert_eq!(
            rt.component_bounds(&id),
            Some(rect(10.0, 20.0, 100.0, 30.0))
        );
        rt.relayout(&doc, rect(0.0, 0.0, 1600.0, 1200.0));
        assert_eq!(
            rt.component_bounds(&id),
            Some(rect(20.0, 40.0, 200.0, 60.0))
        );
        doc.width = 1600.0;
        rt.relayout(&doc, rect(0.0, 0.0, 1600.0, 1200.0));
        assert_eq!(
            rt.component_bounds(&id),
            Some(rect(10.0, 20.0, 100.0, 30.0))
        );
    }

    #[test]
    fn focus_and_capture_are_released_on_hidden_component() {
        let mut doc = DesignDocument::new("Lifecycle", 800.0, 600.0);
        let id = doc.add(
            DesignKind::TextInput,
            "Input",
            rect(10.0, 10.0, 120.0, 30.0),
        );
        let mut rt = DesignRuntime::new();
        rt.sync(&doc);
        rt.relayout(&doc, rect(0.0, 0.0, 800.0, 600.0));
        let pos = Vec2::new(20.0, 20.0);
        assert!(rt.pointer_down(&doc, pos, PointerButton::Primary, &PointerState::default()));
        assert!(rt.ime(&doc, ImeEvent::Preedit("বা".into(), None)));
        assert!(!rt.pointer_up(&doc, pos, PointerButton::Secondary));
        assert_eq!(rt.pressed_button, Some(PointerButton::Primary));
        doc.find_mut(&id).unwrap().visible = false;
        rt.sync(&doc);
        assert!(rt.focused.is_none());
        assert!(rt.composition.is_none());
        assert!(rt.pressed.is_none());
        assert!(!rt.pointer_up(&doc, pos, PointerButton::Primary));
    }

    #[test]
    fn tab_navigation_wraps_and_caret_motion_does_not_emit_changes() {
        let mut doc = DesignDocument::new("Events", 800.0, 600.0);
        let a = doc.add(DesignKind::TextInput, "A", rect(10.0, 10.0, 120.0, 30.0));
        let b = doc.add(DesignKind::Button, "B", rect(10.0, 50.0, 120.0, 30.0));
        let mut rt = DesignRuntime::new();
        rt.sync(&doc);
        assert!(rt.key_down(&doc, Key::Tab, Modifiers::NONE));
        assert_eq!(rt.focused.as_deref(), Some(a.as_str()));
        rt.set_text_by_id(&doc, &a, "abc").unwrap();
        let mut events = Vec::new();
        rt.drain_events_into(&mut events);
        assert_eq!(events.len(), 1);
        assert!(rt.key_down(&doc, Key::ArrowLeft, Modifiers::NONE));
        assert!(rt.events.is_empty());
        assert!(rt.key_down(&doc, Key::Tab, Modifiers::SHIFT));
        assert_eq!(rt.focused.as_deref(), Some(b.as_str()));
        assert!(rt.key_down(&doc, Key::Tab, Modifiers::NONE));
        assert_eq!(rt.focused.as_deref(), Some(a.as_str()));
    }

    #[test]
    fn late_factory_registration_replaces_only_target_instance() {
        struct Custom;
        impl DesignWidget for Custom {
            fn render(
                &mut self,
                _: &mut CommandBuffer,
                _: Rect,
                _: &PointerState,
                _: &ThemePalette,
            ) {
            }
        }
        let mut doc = DesignDocument::new("Factory", 800.0, 600.0);
        let id = doc.add(DesignKind::Viewport, "View", rect(0.0, 0.0, 100.0, 100.0));
        let mut rt = DesignRuntime::new();
        rt.sync(&doc);
        assert!(rt.canvas(&id).is_some());
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls = Arc::clone(&count);
        rt.registry.register_id(&id, move || {
            calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Box::new(Custom)
        });
        rt.sync(&doc);
        rt.sync(&doc);
        assert!(rt.canvas(&id).is_none());
        assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed), 1);
        doc.elements.clear();
        rt.sync(&doc);
        assert!(rt.instances.is_empty());
        assert!(rt.active_factories.is_empty());
    }

    #[test]
    fn same_agent_and_mouse_event_channel_with_ime() {
        let mut doc = DesignDocument::new("Test", 800.0, 600.0);
        let id = doc.add(
            DesignKind::TextInput,
            "Prompt",
            rect(12.0, 12.0, 320.0, 32.0),
        );
        doc.action_bindings.insert(id.clone(), "form.submit".into());
        let mut rt = DesignRuntime::new();
        rt.sync(&doc);
        rt.focused = Some(id.clone());
        assert!(rt.ime(&doc, ImeEvent::Preedit("বা".into(), None)));
        assert!(rt.get(&id).is_none());
        assert!(rt.ime(&doc, ImeEvent::Commit("বাংলা".into())));
        assert_eq!(rt.get(&id), Some(&UiValue::Text("বাংলা".into())));
        rt.take_events();
        rt.activate(&doc, &id).unwrap();
        assert_eq!(rt.take_events()[0].action_id, "form.submit");
        rt.set_text_by_id(&doc, &id, "done").unwrap();
        assert_eq!(rt.get(&id), Some(&UiValue::Text("done".into())));
    }
}

#[cfg(test)]
#[test]
fn retained_instance_storage_stays_compact() {
    // A node editor owns substantial state. Do not reserve that state inline
    // for every other retained widget instance.
    let instance_size = std::mem::size_of::<Instance>();
    let graph_size = std::mem::size_of::<NodeEditor>();
    eprintln!("retained instance: {instance_size} bytes, graph state: {graph_size} bytes");
    assert!(instance_size < graph_size / 2);
}
