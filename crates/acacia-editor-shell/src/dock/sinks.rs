//! Snapshot-to-Slint sink layer.
//!
//! Converts the editor's read-only [`EditorPanelSnapshot`] into the row structs
//! generated from `ui/` and pushes them into one window's [`PanelSurfaces`] —
//! the shared [`EditorBridge`] plus the per-panel contract globals — from which
//! every panel, wherever it is docked, reads its data. [`sync_all`] refreshes
//! everything; [`sync_hints`] refreshes only the groups a command touched,
//! resolving each [`EditorRefreshHint`] against the panel registry in
//! [`acacia_editor::panels`] and the shared-surface table below.
//!
//! Sinks only read the snapshot and write surface properties. They never borrow
//! the editor host or mutate the dock tree, so they are reentrancy-safe against
//! the `run_command` / dock-mutation borrow patterns in `main.rs`.

#[path = "sinks/activity.rs"]
mod activity;
#[path = "sinks/asset_inspector.rs"]
mod asset_inspector;
#[path = "sinks/asset_structure.rs"]
mod asset_structure;
#[path = "sinks/assets.rs"]
mod assets;
#[path = "sinks/hierarchy.rs"]
mod hierarchy;
#[path = "sinks/inspector.rs"]
mod inspector;
#[path = "sinks/options.rs"]
mod options;
#[path = "sinks/preview.rs"]
mod preview;
#[path = "sinks/profiler.rs"]
mod profiler;
#[path = "sinks/status.rs"]
mod status;
#[path = "sinks/target.rs"]
mod target;
#[path = "sinks/timeline.rs"]
mod timeline;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "sinks/ui_document.rs"]
mod ui_document;

#[cfg(test)]
use std::collections::HashMap;
use std::collections::HashSet;
#[cfg(test)]
use std::rc::Rc;

#[cfg(test)]
use acacia_api_desc::ComponentCategory;
#[cfg(test)]
use acacia_editor::asset_tree::FolderNode;
use acacia_editor::panels::{self, PanelRegistrationError};
use acacia_editor::session::EditorRefreshHint;
#[cfg(test)]
use acacia_editor::session::{EditorJobStatus, ScriptChangePolicy, ScriptReloadState};
#[cfg(test)]
use acacia_editor::state::ConsoleEntry;
use acacia_editor::state::EditorPanelSnapshot;
#[cfg(test)]
use acacia_editor::state::ScriptBehaviorEntry;
#[cfg(test)]
use acacia_editor::state::{AssetEntry, InspectorSection, Node};
#[cfg(test)]
use acacia_profiler::{FrameDetail, FrameSummary};
#[cfg(test)]
use slint::Color;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

#[cfg(test)]
use crate::dock::projection::replace_model_rows;
use crate::thumbnails::ThumbnailCache;
#[cfg(test)]
use crate::InspectorRow;
use crate::{
    AnimationContract, AssetPreviewContract, AssetStructureContract, AssetsContract, BuildContract,
    DebuggerContract, EditorBridge, FloatingPanelWindow, GameViewContract, InspectorContract,
    LogContract, MainWindow, ProfilerContract, TasksContract, TimelineContract, ViewportContract,
    WorldHierarchyContract,
};

#[cfg(test)]
use activity::{
    debugger_rows, log_row, task_rows, task_status_label, visible_log_entries, LogOptions,
};
use activity::{set_debugger, set_log, set_tasks};
#[cfg(test)]
use asset_inspector::{css_asset_inspector_rows, node_asset_inspector_rows};
use asset_structure::set_asset_structure;
#[cfg(test)]
use asset_structure::{
    flatten_css_structure, flatten_ui_structure, read_css_asset_source, read_node_asset_nodes,
    selected_asset, selected_node_asset_row,
};
#[cfg(test)]
pub(crate) use assets::asset_kind_icon;
#[cfg(test)]
use assets::{
    asset_data_type_label, asset_icon, asset_row, child_folder_nodes, filtered_assets_in_folder,
    folder_row,
};
use assets::{
    asset_folder_tree_rows, asset_state_label, reference_asset_matches, search_asset_leaf_row,
    set_asset_browser_folder, set_asset_child_folders, set_assets, set_folders,
};
use hierarchy::{child_indices_sorted, root_indices_sorted, set_world_hierarchy};
#[cfg(test)]
use hierarchy::{flatten_hierarchy, hierarchy_issue_summaries, node_kind_icon_token};
#[cfg(any(test, feature = "editor-package-acacia-ui"))]
use inspector::parse_swatch_color;
use inspector::InspectorOptions;
use inspector::{blank_inspector_row, inspector_row, section_header_row, set_inspector};
#[cfg(test)]
use inspector::{inspector_section_rows, inspector_section_rows_for_mode};
#[cfg(test)]
use options::{
    component_options, component_picker_message, component_picker_needs_build,
    filter_assets_by_kind, reference_options,
};
#[cfg(test)]
use preview::asset_has_preview;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use preview::css_source_preview;
#[cfg(test)]
use preview::world_viewport_context;
use preview::{set_asset_preview_context, set_viewport_context};
pub use profiler::sync_profiler;
#[cfg(test)]
use profiler::{
    frame_summary_rows, gpu_pass_rows, phase_rows, profiler_status, span_rows, system_rows,
};
#[cfg(test)]
use status::selected_asset_fields;
use status::{
    set_asset_selection, set_data_asset_types, set_history, set_project, set_selection,
    set_viewport_status,
};
#[cfg(test)]
use timeline::{animation_rows, animation_selected_key, animation_selected_key_index};
use timeline::{set_animation, set_timeline};
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use ui_document::{
    css_swatch_color, read_ui_document_outline, ui_document_error_row, ui_document_inspector_rows,
    ui_document_prepare_authoring_row, ui_document_target_asset,
};

/// Every Slint global one window's sinks publish into, resolved together.
///
/// Slint globals are per-component-instance, so a panel's contract global on a
/// floating window is a different property set from MAIN's. Resolving them as
/// one bundle keeps a whole sync pass on a single window's copies: the
/// asset-structure sink publishes into the same instance that `set_inspector`
/// and `set_asset_preview_context` read back later in the pass. Moving a panel
/// group off `EditorBridge` adds its contract global here and changes no sink
/// signature.
pub struct PanelSurfaces<'a> {
    bridge: EditorBridge<'a>,
    world_hierarchy: WorldHierarchyContract<'a>,
    asset_structure: AssetStructureContract<'a>,
    inspector: InspectorContract<'a>,
    assets: AssetsContract<'a>,
    asset_preview: AssetPreviewContract<'a>,
    log: LogContract<'a>,
    debugger: DebuggerContract<'a>,
    profiler: ProfilerContract<'a>,
    tasks: TasksContract<'a>,
    viewport: ViewportContract<'a>,
    game_view: GameViewContract<'a>,
    timeline: TimelineContract<'a>,
    animation: AnimationContract<'a>,
    build: BuildContract<'a>,
}

impl<'a> PanelSurfaces<'a> {
    /// State several panels and the window chrome share.
    pub(crate) fn bridge(&self) -> &EditorBridge<'a> {
        &self.bridge
    }

    /// The World Hierarchy panel's own rows, view-state and actions.
    pub(crate) fn world_hierarchy(&self) -> &WorldHierarchyContract<'a> {
        &self.world_hierarchy
    }

    /// The Asset Structure panel's own rows, view-state and actions.
    pub(crate) fn asset_structure(&self) -> &AssetStructureContract<'a> {
        &self.asset_structure
    }

    /// The Inspector panel's own rows, target description, view-state and actions.
    pub(crate) fn inspector(&self) -> &InspectorContract<'a> {
        &self.inspector
    }

    /// The Assets browser's own rows, folder tree, view-state and actions.
    pub(crate) fn assets(&self) -> &AssetsContract<'a> {
        &self.assets
    }

    /// The Asset Preview panel's own status, frames, geometry and actions.
    pub(crate) fn asset_preview(&self) -> &AssetPreviewContract<'a> {
        &self.asset_preview
    }

    /// The Log panel's own rows, selected-entry detail, view-state and actions.
    pub(crate) fn log(&self) -> &LogContract<'a> {
        &self.log
    }

    /// The Debugger panel's own runtime and script-reload diagnostic rows.
    pub(super) fn debugger(&self) -> &DebuggerContract<'a> {
        &self.debugger
    }

    /// The Profiler panel's own live telemetry, control state and actions.
    pub(super) fn profiler(&self) -> &ProfilerContract<'a> {
        &self.profiler
    }

    /// The Tasks panel's own background-job rows and actions.
    pub(super) fn tasks(&self) -> &TasksContract<'a> {
        &self.tasks
    }

    /// The Viewport panel's presentation, geometry, controls and actions.
    pub(crate) fn viewport(&self) -> &ViewportContract<'a> {
        &self.viewport
    }

    /// The Game View panel's presentation, profile state, geometry and actions.
    pub(crate) fn game_view(&self) -> &GameViewContract<'a> {
        &self.game_view
    }

    /// The Timeline panel's rows, status, view-state and actions.
    pub(crate) fn timeline(&self) -> &TimelineContract<'a> {
        &self.timeline
    }

    /// The Animation panel's lane/key rows, status, view-state and actions.
    pub(crate) fn animation(&self) -> &AnimationContract<'a> {
        &self.animation
    }

    /// The Build panel's targets, profile state, status and actions.
    pub(crate) fn build(&self) -> &BuildContract<'a> {
        &self.build
    }
}

pub trait BridgeSurface: ComponentHandle {
    fn panel_surfaces(&self) -> PanelSurfaces<'_>;
}

impl BridgeSurface for MainWindow {
    fn panel_surfaces(&self) -> PanelSurfaces<'_> {
        PanelSurfaces {
            bridge: self.global::<EditorBridge>(),
            world_hierarchy: self.global::<WorldHierarchyContract>(),
            asset_structure: self.global::<AssetStructureContract>(),
            inspector: self.global::<InspectorContract>(),
            assets: self.global::<AssetsContract>(),
            asset_preview: self.global::<AssetPreviewContract>(),
            log: self.global::<LogContract>(),
            debugger: self.global::<DebuggerContract>(),
            profiler: self.global::<ProfilerContract>(),
            tasks: self.global::<TasksContract>(),
            viewport: self.global::<ViewportContract>(),
            game_view: self.global::<GameViewContract>(),
            timeline: self.global::<TimelineContract>(),
            animation: self.global::<AnimationContract>(),
            build: self.global::<BuildContract>(),
        }
    }
}

impl BridgeSurface for FloatingPanelWindow {
    fn panel_surfaces(&self) -> PanelSurfaces<'_> {
        PanelSurfaces {
            bridge: self.global::<EditorBridge>(),
            world_hierarchy: self.global::<WorldHierarchyContract>(),
            asset_structure: self.global::<AssetStructureContract>(),
            inspector: self.global::<InspectorContract>(),
            assets: self.global::<AssetsContract>(),
            asset_preview: self.global::<AssetPreviewContract>(),
            log: self.global::<LogContract>(),
            debugger: self.global::<DebuggerContract>(),
            profiler: self.global::<ProfilerContract>(),
            tasks: self.global::<TasksContract>(),
            viewport: self.global::<ViewportContract>(),
            game_view: self.global::<GameViewContract>(),
            timeline: self.global::<TimelineContract>(),
            animation: self.global::<AnimationContract>(),
            build: self.global::<BuildContract>(),
        }
    }
}

/// Build every panel model and scalar property from the snapshot. Called at
/// startup and after any command whose effects are broad. The `thumbs` cache is
/// consulted while building the asset grid; it lives on the UI thread because it
/// holds non-`Send` `slint::Image`s.
pub fn sync_all(
    window: &impl BridgeSurface,
    snapshot: &EditorPanelSnapshot,
    thumbs: &ThumbnailCache,
) {
    let surfaces = window.panel_surfaces();
    set_world_hierarchy(&surfaces, snapshot);
    set_asset_structure(&surfaces, snapshot);
    set_inspector(&surfaces, snapshot);
    set_folders(&surfaces, snapshot);
    set_asset_child_folders(&surfaces, snapshot);
    set_assets(&surfaces, snapshot, thumbs);
    set_asset_browser_folder(&surfaces, snapshot);
    set_log(&surfaces, snapshot);
    set_debugger(&surfaces, snapshot);
    set_tasks(&surfaces, snapshot);
    set_timeline(&surfaces, snapshot);
    set_animation(&surfaces, snapshot);
    set_project(&surfaces, snapshot);
    set_history(&surfaces, snapshot);
    set_viewport_status(&surfaces, snapshot);
    set_viewport_context(&surfaces, snapshot);
    set_asset_preview_context(&surfaces, snapshot);
    set_selection(&surfaces, snapshot);
    set_asset_selection(&surfaces, snapshot);
}

/// Refresh only the panel groups implied by `hints`, reusing the same setters as
/// [`sync_all`]. Called after a command dispatches.
///
/// Each hint runs the sinks of every registry panel that declares it (see
/// [`acacia_editor::panels`]) followed by the shared surfaces that list it. The
/// setter ORDER inside one hint pass is not the order the deleted seven-arm
/// match used: same-pass membership, not sequence, is the observable contract.
/// Every sink projects the same immutable snapshot onto its own surface
/// properties, and Slint defers `changed` callbacks to the event loop, so no
/// panel can observe an intermediate state of the pass. The one exception is
/// ordered by construction: `set_asset_structure` publishes the
/// `asset-structure-*` and `ui-document-selected-*` properties that
/// `set_inspector` and `set_asset_preview_context` read back, and the table
/// below keeps the asset-structure panel ahead of both, exactly as the arms did.
/// The whole pass runs against one window's [`PanelSurfaces`], so those readers
/// read the very instance the asset-structure sink just wrote.
pub fn sync_hints(
    window: &impl BridgeSurface,
    snapshot: &EditorPanelSnapshot,
    hints: &[EditorRefreshHint],
    thumbs: &ThumbnailCache,
) {
    let surfaces = window.panel_surfaces();
    for hint in hints {
        for setter in hint_setters(hint) {
            setter.run(&surfaces, snapshot, thumbs);
        }
    }
    set_viewport_context(&surfaces, snapshot);
    set_asset_preview_context(&surfaces, snapshot);
}

// --- Hint participation -----------------------------------------------------
//
// Which sinks a hint drives used to be a hand-listed sequence per match arm, so
// a new panel refreshed only if someone remembered to edit the arms. It is data
// now, in two tables: the sinks each registry panel owns, and the surfaces that
// no single panel owns. A panel's hints come from its registry descriptor, so
// the kernel decides participation and the shell only says which setter
// publishes which panel.

/// One surface setter, carried with the setter's own name so the tables can be
/// verified against the registry and reported by name when they drift.
#[derive(Clone, Copy)]
struct SinkSetter {
    /// Dispatch never reads the name; the tests that hold this dispatch to the
    /// arms it replaced report drift by it.
    #[cfg_attr(not(test), allow(dead_code))]
    name: &'static str,
    apply: SinkApply,
}

/// The two sink shapes. Most sinks project the snapshot alone; the asset grid
/// also consults the UI-thread thumbnail cache.
#[derive(Clone, Copy)]
enum SinkApply {
    Snapshot(fn(&PanelSurfaces, &EditorPanelSnapshot)),
    Thumbnails(fn(&PanelSurfaces, &EditorPanelSnapshot, &ThumbnailCache)),
}

impl SinkSetter {
    fn run(
        self,
        surfaces: &PanelSurfaces,
        snapshot: &EditorPanelSnapshot,
        thumbs: &ThumbnailCache,
    ) {
        match self.apply {
            SinkApply::Snapshot(setter) => setter(surfaces, snapshot),
            SinkApply::Thumbnails(setter) => setter(surfaces, snapshot, thumbs),
        }
    }
}

/// Name a sink from its own identifier, so a table entry can never disagree with
/// the function it calls.
macro_rules! sink {
    ($setter:ident) => {
        SinkSetter {
            name: stringify!($setter),
            apply: SinkApply::Snapshot($setter),
        }
    };
    (thumbnails $setter:ident) => {
        SinkSetter {
            name: stringify!($setter),
            apply: SinkApply::Thumbnails($setter),
        }
    };
}

/// The sinks that publish one registry panel. The hints they answer are the
/// panel's own `refresh` list, so this table never restates them.
struct PanelSinkBinding {
    id: &'static str,
    setters: &'static [SinkSetter],
}

/// Every panel in the registry, in registry order. Game View, Graph and the
/// Profiler read live engine state rather than the snapshot, so they bind no
/// sink and their descriptors declare no hints; they are listed anyway so
/// [`verify_panel_sink_bindings`] can prove the table covers the registry.
static PANEL_SINKS: &[PanelSinkBinding] = &[
    PanelSinkBinding {
        id: panels::WORLD_HIERARCHY,
        setters: &[sink!(set_world_hierarchy)],
    },
    PanelSinkBinding {
        id: panels::ASSET_STRUCTURE,
        setters: &[sink!(set_asset_structure)],
    },
    PanelSinkBinding {
        id: panels::VIEWPORT,
        setters: &[sink!(set_viewport_status)],
    },
    PanelSinkBinding {
        id: panels::ASSET_PREVIEW,
        setters: &[sink!(set_asset_preview_context)],
    },
    PanelSinkBinding {
        id: panels::GAME_VIEW,
        setters: &[],
    },
    PanelSinkBinding {
        id: panels::GRAPH,
        setters: &[],
    },
    PanelSinkBinding {
        id: panels::INSPECTOR,
        setters: &[sink!(set_inspector)],
    },
    PanelSinkBinding {
        id: panels::ASSETS,
        setters: &[
            sink!(set_folders),
            sink!(set_asset_child_folders),
            sink!(thumbnails set_assets),
            sink!(set_asset_browser_folder),
        ],
    },
    PanelSinkBinding {
        id: panels::LOG,
        setters: &[sink!(set_log)],
    },
    PanelSinkBinding {
        id: panels::DEBUGGER,
        setters: &[sink!(set_debugger)],
    },
    PanelSinkBinding {
        id: panels::PROFILER,
        setters: &[],
    },
    PanelSinkBinding {
        id: panels::TIMELINE,
        setters: &[sink!(set_timeline)],
    },
    PanelSinkBinding {
        id: panels::ANIMATION,
        setters: &[sink!(set_animation)],
    },
    PanelSinkBinding {
        id: panels::BUILD,
        setters: &[sink!(set_project)],
    },
    PanelSinkBinding {
        id: panels::TASKS,
        setters: &[sink!(set_tasks)],
    },
];

/// A surface no single panel owns, with the hints that drive it.
struct SharedSinkBinding {
    setter: SinkSetter,
    refresh: &'static [EditorRefreshHint],
}

/// Shared state that several panels and the window chrome read at once, so no
/// panel descriptor can carry its participation.
static SHARED_SURFACES: &[SharedSinkBinding] = &[
    // Undo/redo affordances: the Edit menu and the title bar's dirty state.
    SharedSinkBinding {
        setter: sink!(set_history),
        refresh: &[
            EditorRefreshHint::World,
            EditorRefreshHint::History,
            EditorRefreshHint::Project,
        ],
    },
    // Node selection state, read by the hierarchy, the inspector header and the
    // selection-gated menu items.
    SharedSinkBinding {
        setter: sink!(set_selection),
        refresh: &[
            EditorRefreshHint::World,
            EditorRefreshHint::History,
            EditorRefreshHint::Inspector,
        ],
    },
    // Asset selection state. The inspector header's path subtitle reads
    // `selected-asset-path` from here, so an Inspector hint (select, and
    // undo/redo of a selection) must republish it in the same pass — otherwise
    // undoing back to an asset target leaves the header one refresh stale.
    SharedSinkBinding {
        setter: sink!(set_asset_selection),
        refresh: &[EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
    },
    // The "New Data Asset" menu. A script build refreshes the asset registry
    // under an Assets hint, so freshly harvested types reach the menu with it.
    SharedSinkBinding {
        setter: sink!(set_data_asset_types),
        refresh: &[EditorRefreshHint::Assets],
    },
];

/// The sinks one hint drives, in dispatch order: participating panels in
/// registry order, then the shared surfaces.
fn hint_setters(hint: &EditorRefreshHint) -> impl Iterator<Item = SinkSetter> + '_ {
    let panel_sinks = PANEL_SINKS
        .iter()
        .filter(move |binding| panel_participates(binding.id, hint))
        .flat_map(|binding| binding.setters.iter().copied());
    let shared_sinks = SHARED_SURFACES
        .iter()
        .filter(move |binding| binding.refresh.contains(hint))
        .map(|binding| binding.setter);
    panel_sinks.chain(shared_sinks)
}

/// Whether the registry says this panel participates in `hint`.
fn panel_participates(id: &str, hint: &EditorRefreshHint) -> bool {
    panels::descriptor(id).is_some_and(|descriptor| descriptor.refresh.contains(hint))
}

/// Fail loudly at boot if the registry and [`PANEL_SINKS`] have drifted: a panel
/// with no binding would silently stop refreshing, and a binding for an unknown
/// id would never run.
pub fn verify_panel_sink_bindings() -> Result<(), PanelRegistrationError> {
    panels::verify_panel_bindings(PANEL_SINKS.iter().map(|binding| binding.id))
}

/// Rebuild only the hierarchy rows from the panels' current view-state. Used by
/// the view-state callbacks (expand/collapse, filter, selection-set edits) that
/// change nothing in the editor model but still need the rows recomputed.
pub fn sync_hierarchies(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let surfaces = window.panel_surfaces();
    set_world_hierarchy(&surfaces, snapshot);
    set_asset_structure(&surfaces, snapshot);
    set_viewport_context(&surfaces, snapshot);
    set_asset_preview_context(&surfaces, snapshot);
}

pub fn sync_inspector(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let surfaces = window.panel_surfaces();
    set_inspector(&surfaces, snapshot);
}

pub fn sync_console(window: &impl BridgeSurface, snapshot: &EditorPanelSnapshot) {
    let surfaces = window.panel_surfaces();
    set_log(&surfaces, snapshot);
    set_debugger(&surfaces, snapshot);
}

/// Collect a Slint `[string]` model into a set of owned ids.
fn id_set(model: &ModelRc<SharedString>) -> HashSet<String> {
    model.iter().map(|value| value.to_string()).collect()
}

fn vec_model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

// --- Profiler panel ---------------------------------------------------------
//
// Unlike the panels above, the profiler is NOT snapshot-driven: its data is live
// engine telemetry read from the viewport renderer each tick (see `main.rs`), so
// it has no `EditorRefreshHint` and is not wired into `sync_all`/`sync_hints`.

/// One-frame budget at 60 fps; frames above this color their bar red.
#[cfg(test)]
#[path = "sinks/tests/mod.rs"]
mod tests;
