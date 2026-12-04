//! `ui-widgets`: Commercial-grade creative controls and studio workspaces.

pub mod accordion;
pub mod adapters;
#[cfg(feature = "aivn")]
pub mod aivn;
pub mod animated_controls;
pub mod breadcrumbs;
pub mod canvas;
pub mod canvas_host;
pub mod code_view;
pub mod color_picker;
pub mod command_palette;
pub mod controls;
pub mod data_table;
pub mod dock_view;
pub mod hierarchy_tree;
pub mod icon_cache;
pub mod input;
pub mod input_prompt;
pub mod inspector;
pub mod keyframe_editor;
pub mod line_plot;
pub mod meter;
pub mod navigation_rail;
pub mod node_editor;
pub mod project_hub;
pub mod property_inspector;
pub mod range_slider;
pub mod rich_text;
pub mod scientific;
pub mod studio;
pub mod studio_cards;
pub mod studio_parts;
pub mod stylebox;
pub mod tab_strip;
pub mod text_area;
pub mod timeline;
pub mod tooltip;
pub mod type_scale;
pub mod ui;
pub mod vector_editor;
pub mod view_overlay;
pub mod viewport;
pub mod virtual_list;
pub mod visual_effects;
pub mod workspace_host;
pub mod workstation;

pub use accordion::{Accordion, AccordionItemState};
pub use breadcrumbs::{BreadcrumbItem, Breadcrumbs};
pub use color_picker::{ColorWheel, HsvColor};
pub use icon_cache::{CachedVectorIcon, IconAtlas, IntoStudioIcon, StudioIcon};
pub use input::{
    render_checkbox, render_dropdown, render_model_card, render_progress_bar,
    render_segmented_tabs, render_stat_card, render_text_input, render_toggle, CheckboxState,
    DropdownState, ProgressState,
};
pub use navigation_rail::{
    NavigationRail, NavigationRailItem, RailAlignment, RailAnchor, RailLabelMode,
};
pub use project_hub::{project_hub, HubAction, HubProject, HubStart, ProjectHub};
pub use range_slider::RangeSlider;
pub use rich_text::{ChatMessage, ChatRole, ChatTranscript, MarkdownView};
pub use scientific::{
    benchmark_bars, nearest_sample, scientific_chart, sparkline, BenchmarkBar, NamedSeries,
    SampleHit,
};
pub use studio::{glyphs, ButtonKind, Glyph, Interaction, Studio, Tone};
pub use studio_cards::{card_grid, DropCard, DropCardResponse};
pub use studio_parts::{
    agent_card, channel_row, chip, code_block, composer, message_block, model_card, search_field,
    segmented, task_card, ComposerOut, MessageRole,
};
pub use tooltip::TooltipOverlay;
pub use type_scale::{TextStyle, TypeRole};
pub use ui::{KathamoUi, KolponaUi, Response};
pub use view_overlay::{
    axis_gizmo, axis_on_screen, corner_rect, view_badge, AxisView, Corner, AXIS_VIEWS,
};
pub use workstation::{
    workstation_regions, FieldError, FormValidation, TableInteraction, TableSort, UiDensity,
    WorkstationRegions,
};

pub use ui_text as text;
pub use ui_text::{FontAssetMeta, FontDefaults, FontManifest, FontRegistry};
pub use ui_themes as theme;
pub use ui_themes::{
    metrics, typography, StateTokens, StudioFontBinaries, StudioTheme, ThemeMode, ThemePalette,
    TypographyScale,
};

pub use adapters::{
    ModelSelectorAdapter, ServiceStatusAdapter, TaskProgressAdapter, ToolConfigAdapter,
};
pub use animated_controls::{AnimatedDisclosure, AnimatedProgress, DisclosureLayout};
pub use canvas::{CanvasShape, InfiniteCanvas};
pub use canvas_host::{CanvasHost, CanvasHostKind, CanvasStroke, CanvasTool, StrokeHistory};
pub use command_palette::{CommandPalette, PaletteCommand};
pub use controls::{
    render_badge, render_button, render_button_pressed, render_glass_card, render_status_pill,
    ButtonStyle, NumericScrubber,
};
pub use data_table::{TableColumn, TableView};
pub use dock_view::{DockTreeView, DraggingTabState};
pub use hierarchy_tree::{HierarchyEvent, HierarchyItem, HierarchyTree};
pub use input_prompt::{InputPrompt, PromptKind, PromptOutcome, PromptValue};
pub use inspector::PropertyInspector;
pub use keyframe_editor::{
    compile_author_keys, validate_author_keys, AuthorKey, KeyframeEdit, KeyframeEditor,
};
pub use line_plot::{draw_line_plot, PlotBounds, PlotSeries};
pub use node_editor::{GraphNode, NodeConnection, NodeEditor, NodeGroup, NodePin};
pub use property_inspector::{
    MetadataPropertyInspector, PropertyChangedEvent, PropertyItem, PropertyValue,
};
pub use stylebox::{InteractionState, Shadow, StyleBox};
pub use text_area::TextArea;
pub use timeline::{
    ClipEdge, Timeline, TimelineClip, TimelineGeometry, TimelineHit, TimelineKeyframeIndex,
    TimelineTrack, TimelineView,
};
pub use vector_editor::{HandleKind, PathHandle, PathPointEdit, VectorPathEditor};
pub use viewport::ViewportTransform;
pub use virtual_list::VirtualListState;
pub use visual_effects::{
    animated_panel, highlight_sweep, kinetic_text, revealed_text, GraphemeReveal,
};
pub use workspace_host::{CreativeDocument, PresentationMode, WorkspaceHost};
