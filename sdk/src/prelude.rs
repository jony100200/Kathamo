//! Convenient Master Prelude for Kathamo SDK.
//!
//! ```rust
//! use kathamo::prelude::*;
//! ```

// 1. Math & Primitives
pub use ui_core::{
    resolve_grid_layout, resolve_stack_layout, resolve_wrap_layout, Breakpoint, Color,
    CornerRadius, Rect, SizeConstraint, Stroke, Vec2,
};

// 2. State & Data Binding
pub use ui_core::{
    stagger_time, Ease, FrameRate, MotionKey, MotionPose, MotionPreset, MotionTrack, TrackError,
};
pub use ui_core::{ActionBus, ReversibleEdit, Signal, Store, TransactionHistory, UndoManager};
pub use ui_core::{
    MotionClip, MotionSequence, Playback, SequenceError, SequenceSample, TransformPose,
    TransformSequence, Transition,
};
pub use ui_render::AffineImage;
pub use ui_render::{pose_transform, MotionPath, PathPose};
pub use ui_render::{
    FillRule, GradientSpread, PathError, PathRasterSpec, VectorCap, VectorElement, VectorJoin,
    VectorPaint, VectorPath, VectorPoint, VectorStop, VectorStroke, VectorTransform,
};
#[cfg(feature = "vector-mesh")]
pub use ui_render::{MeshGradient, VectorMesh};
pub use ui_render::{SvgError, VectorAsset, VectorFrame};
pub use ui_widgets::{
    animated_panel, highlight_sweep, kinetic_text, revealed_text, AnimatedDisclosure,
    AnimatedProgress, DisclosureLayout, GraphemeReveal, HandleKind, PathHandle, PathPointEdit,
    TextStyle, TypeRole, VectorPathEditor,
};

// 3. Platform & Input
pub use ui_platform::{
    DpiScale, FocusManager, ImeEvent, Key, Modifiers, PointerButton, PointerState, Shortcut,
    TextInputEvent,
};

// 4. Render & Commands
pub use ui_render::{
    AdaptiveProfile, BackendKind, CommandBuffer, CpuBackend, DrawCommand, GpuBackend,
    GpuResourceBudget, GpuResourceStats, ImageResidency, RenderBackend, RenderStats,
    RenderingProfile, ResourcePressure, ResourceSample,
};

// 5. Themes & Design Tokens
pub use ui_themes::{StudioTheme, ThemeMode, ThemePalette};

// 6. Docking & Workspace Geometry
pub use ui_core::{DockDropZone, DockNode, DockTabPanel, DockTree, SplitAxis};

// 7. Core Workspace & Editors
pub use crate::editors::{
    AssetBrowserEditor, CanvasEditor, ConsoleEditor, Editor, EditorDescriptor, EditorRegistry,
    HierarchyEditor, InspectorEditor, NodeGraphEditor, TimelineEditor,
};
pub use crate::workspace::{DetachedPanel, Workspace, WorkspaceHost, WorkspacePreset};

pub use crate::designer::{
    DesignDocument, DesignElement, DesignKind, DesignPlacement, DesignTemplate,
    VersionedDesignDocument,
};
pub use crate::graph_document::GraphDocument;
pub use crate::runtime::{
    ComponentRegistry, DesignRuntime, DesignWidget, ResponsiveRule, UiEvent, UiEventKind, UiValue,
};

// 8. Creative Components
pub use crate::components::{
    AssetBrowser, AssetItem, AssetViewMode, ConsoleLogEntry, ConsoleLogLevel, ConsoleView,
    ContextMenu, DialogAction, DialogHost, Menu, MenuBar, MenuItem, NotificationHost,
    NotificationLevel, NotificationToast,
};

// 9. Declarative Layout Builder
pub use crate::layout::{LayoutBuilder, LayoutDirection};

// 10. Application Lifecycle & Context
pub use crate::app::{
    AppContext, FileDropEvent, FileDropQueue, HeadlessAppRunner, ImageFrame, KathamoApp, UiWaker,
    WindowRequest,
};
#[cfg(target_os = "android")]
pub use crate::native::{run_android, AndroidApp};
pub use crate::native::{run_native, NativeAppRunner};

// 11. Agent Inspection & Verification
pub use crate::inspect::InterfaceInspector;
pub use ui_core::{UiInspectorNode, UiInspectorSnapshot};

// 12. Standard Widgets
pub use ui_widgets::{
    benchmark_bars, nearest_sample, scientific_chart, sparkline, workstation_regions, BenchmarkBar,
    FieldError, FormValidation, NamedSeries, SampleHit, TableInteraction, TableSort, UiDensity,
    WorkstationRegions,
};
pub use ui_widgets::{
    compile_author_keys, validate_author_keys, AuthorKey, KeyframeEdit, KeyframeEditor,
};
pub use ui_widgets::{
    draw_line_plot, CanvasHost, CanvasHostKind, CanvasStroke, CanvasTool, ChatMessage, ChatRole,
    ChatTranscript, GraphNode, HierarchyEvent, HierarchyItem, HierarchyTree, KathamoUi, KolponaUi,
    MarkdownView, MetadataPropertyInspector, NodeConnection, NodeEditor, NodeGroup, NodePin,
    PlotBounds, PlotSeries, PropertyChangedEvent, PropertyItem, PropertyValue, Response,
    StrokeHistory, TableColumn, TableView, Timeline, TimelineKeyframeIndex, TimelineTrack,
    ViewportTransform,
};
pub use ui_widgets::{TimelineGeometry, TimelineView};
