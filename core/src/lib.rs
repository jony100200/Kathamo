//! `ui-core`: Foundational math, layout, docking, anchor/offset system, state, and task primitives.
//! Pure Rust, zero platform dependencies, strictly non-blocking.

pub mod adjacency;
pub mod anchor;
pub mod animation;
pub mod dock_tree;
pub mod docking;
pub mod id;
pub mod inspector_api;
pub mod layout;
pub mod math;
pub mod modifier;
pub mod motion;
pub mod redux;
pub mod sequence;
pub mod state;
pub mod task;
pub mod text_edit;

pub use adjacency::FlatAdjacency;
pub use anchor::{Anchors, Offsets};
pub use animation::{
    stagger_time, Ease, FrameRate, MotionKey, MotionPose, MotionPreset, MotionTrack, TrackError,
};
pub use dock_tree::{
    ComputedLeafLayout, ComputedSplitterLayout, DockDropZone, DockNode, DockTabPanel, DockTree,
    SplitAxis, WorkspaceLayout,
};
pub use docking::{DockPanel, DockSlot, DockWorkspace, ResolvedDockLayout};
pub use id::ElementId;
pub use inspector_api::{UiInspectorNode, UiInspectorSnapshot};
pub use layout::{
    resolve_grid_layout, resolve_stack_layout, resolve_wrap_layout, Alignment, Breakpoint,
    Direction, LayoutItem, SizeConstraint,
};
pub use math::{Color, CornerRadius, Margin, Padding, Rect, Stroke, Vec2};
pub use modifier::Modifier;
pub use redux::{Reducer, ReversibleEdit, Store, TransactionHistory, UndoManager};
pub use sequence::{
    MotionClip, MotionSequence, Playback, SequenceError, SequenceSample, TransformPose,
    TransformSequence, Transition,
};
pub use state::{ActionBus, Signal};
pub use task::{TaskController, TaskId, TaskReceipt, TaskReporter, TaskStatus};
pub use text_edit::TextEditBuffer;
