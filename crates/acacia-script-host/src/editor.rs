//! Editor extensions declared by a Rust plugin.
//!
//! A project's plugin crate declares its editor surface the way it declares
//! scripts: as plain `'static` data appended to a linkme distributed slice.
//! [`EDITOR_DECLARATIONS`] is the editor twin of
//! [`crate::export::SCRIPT_RECORD_BUILDERS`]. The std-only `document`
//! renderer turns the declarations into the same document the C# editor
//! emits.
//!
//! Declarations remain plain data, available without std or editor engine
//! dependencies. The optional std renderer owns JSON translation. Attributes
//! also emit executable registrations in [`EDITOR_CALLBACKS`]; these run only
//! in the editor, through acacia-editor-rs's session context.
//!
//! A declaration is one `static` element of the slice. `linkme` is re-exported
//! under [`crate::export::linkme`] so the plugin needs no dependency of its
//! own on it, and `#[linkme(crate = ...)]` points linkme's generated code back
//! at that re-export - the same pair the `#[script]` expansion emits:
//!
//! ```text
//! use acacia_script_host::editor::{
//!     EditorDeclaration, EditorDeclarationKind, EditorWindowDescriptor, EDITOR_DECLARATIONS,
//! };
//!
//! #[::acacia_script_host::export::linkme::distributed_slice(EDITOR_DECLARATIONS)]
//! #[linkme(crate = ::acacia_script_host::export::linkme)]
//! static NOTES_WINDOW: EditorDeclaration = EditorDeclaration {
//!     plugin: "notes",
//!     kind: EditorDeclarationKind::Window(EditorWindowDescriptor {
//!         id: "notes.window",
//!         title: "Notes",
//!         category: "General",
//!         default_dock_area: "Right",
//!         instances: acacia_script_manifest::editor::EditorWindowInstances::Single,
//!         opens: &[],
//!     }),
//! };
//! ```
//!
//! Like [`crate::export`], this module carries a `#[used]` slice, so it
//! rides the same `plugin` feature gate: exactly one image in a process may
//! compile it, or linkme's duplicate-slice guard rejects the merged binary.

use ::linkme::distributed_slice;
pub use acacia_script_manifest::editor::EditorWindowInstances;
mod gizmo;
pub use gizmo::{EDITOR_GIZMO_CALLBACKS, EditorGizmoCallback, GizmoFieldError, GizmoInput, GizmoTarget, GizmoType};

#[cfg(feature = "std")]
pub mod document;

pub use acacia_core::AssetId;

/// One editor extension, declared by one plugin.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorDeclaration {
    /// The declaring plugin's name. A Rust plugin has no managed assembly
    /// file, so this name is what the host reports
    /// in place of the managed side's loaded assembly name.
    pub plugin: &'static str,
    /// What the plugin declares.
    pub kind: EditorDeclarationKind,
}

/// The kinds of editor extension, one variant per list in the host's
/// startup declaration document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorDeclarationKind {
    /// A route a script serves.
    Route(EditorRoute),
    /// A dockable editor window.
    Window(EditorWindowDescriptor),
    /// An invocable editor command.
    Command(EditorCommand),
    /// A menu entry that invokes a command.
    MenuItem(EditorMenuItem),
    /// A keyboard shortcut bound to a command.
    Shortcut(EditorShortcut),
    /// A node the create menu can spawn.
    NodeCreation(EditorNodeCreation),
    /// A viewport tool.
    Tool(EditorToolDescriptor),
    /// An action offered on an asset.
    AssetAction(EditorAssetAction),
    /// A thumbnail provider for an asset kind.
    AssetPreviewProvider(EditorAssetPreviewProvider),
    /// A viewport overlay.
    Overlay(EditorOverlayDescriptor),
    /// The `ComponentEditor<T>` of a component type.
    ComponentEditor(EditorComponentEditor),
    FieldDrawer(EditorFieldDrawer),
    /// A build-pipeline processor.
    BuildProcessor(EditorBuildProcessor),
    /// An asset-pipeline postprocessor.
    AssetPostprocessor(EditorAssetPostprocessor),
    /// A function the editor runs at one code or play-mode lifecycle point.
    Hook(EditorHook),
    /// A function that draws gizmos for the nodes carrying one component.
    GizmoDrawer(EditorGizmoDrawer),
    /// A page of the settings window.
    SettingsPage(EditorSettingsPage),
    /// The schema of a graph domain.
    GraphSchema(EditorGraphSchema),
    /// A live runtime overlay adapter for a graph domain.
    GraphLiveAdapter(EditorGraphLiveAdapter),
    /// An inline node preview provider for a graph domain.
    GraphNodePreviewProvider(EditorGraphNodePreviewProvider),
}

/// A route a script serves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorRoute {
    /// Owner-first name, unique in the project.
    pub name: &'static str,
    /// What the route does.
    pub description: &'static str,
    /// One of `launcher`, `project`, `session`, `window`.
    pub scope: &'static str,
    /// `query` or `mutation`.
    pub kind: &'static str,
    /// Whether agents may list and run it.
    pub agent: bool,
}

/// A dockable editor window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorWindowDescriptor {
    /// Stable window id.
    pub id: &'static str,
    /// Window title.
    pub title: &'static str,
    /// Grouping shown in the window menu.
    pub category: &'static str,
    /// One of `Left`, `Right`, `Top`, `Bottom`, `Center`, `Floating`.
    pub default_dock_area: &'static str,
    /// Whether a request may open another instance of this window type.
    pub instances: acacia_script_manifest::editor::EditorWindowInstances,
    /// The assets this window opens from the asset browser.
    pub opens: &'static [EditorWindowOpens],
}

/// An asset a window opens: its data type and its file extension, without the
/// dot. When several windows open one asset, the lowest `order` opens it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorWindowOpens {
    pub data_type: &'static str,
    pub extension: &'static str,
    pub order: i32,
}

/// Compile-time field metadata for generated window state codecs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorWindowField {
    pub declaring_type: &'static str,
    pub name: &'static str,
    pub schema: &'static str,
}

/// Data twin of the managed generated codec; executable Rust windows are separate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorWindowCodec {
    pub fields: &'static [EditorWindowField],
}

impl EditorWindowCodec {
    pub const FORMAT_VERSION: u16 = 0;
}

/// An invocable editor command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorCommand {
    /// Stable command id, the target of menu items and shortcuts.
    pub id: &'static str,
    /// Name shown in menus and the command palette.
    pub display_name: &'static str,
    /// Grouping shown in the command palette.
    pub category: &'static str,
    /// One-line description.
    pub description: &'static str,
}

/// A menu entry that invokes a command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorMenuItem {
    /// Slash-separated menu path.
    pub path: &'static str,
    /// The command this entry invokes.
    pub command_id: &'static str,
    /// Sort order within the menu.
    pub order: i32,
}

/// A keyboard shortcut bound to a command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorShortcut {
    /// The command this shortcut invokes.
    pub command_id: &'static str,
    /// The chord, as in `Ctrl+Shift+B`.
    pub shortcut: &'static str,
    /// The window id the shortcut is limited to, or `None` for one that works
    /// anywhere in the editor.
    pub context: Option<&'static str>,
}

/// A component type named by a node creation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorComponentType {
    /// The component's stable id, as the registry knows it.
    pub stable_id: &'static str,
    /// Name shown in the inspector.
    pub display_name: &'static str,
}

/// A node the create menu can spawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorNodeCreation {
    /// Stable creation id.
    pub id: &'static str,
    /// Slash-separated create-menu path.
    pub menu_path: &'static str,
    /// Name of the created node.
    pub display_name: &'static str,
    /// One of `general`, `2d`, `3d`.
    pub dimension: &'static str,
    /// Components attached to the created node.
    pub components: &'static [EditorComponentType],
    /// Icon shown beside the entry.
    pub icon_id: &'static str,
    /// Sort order within the create menu.
    pub order: i32,
    /// How the created node is placed in the scene.
    pub placement: &'static str,
    /// The command the entry runs in place of creating the node itself, as a
    /// `Create/...` menu item lowers.
    pub command_id: Option<&'static str>,
}

/// A viewport tool.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorToolDescriptor {
    /// Stable tool id.
    pub id: &'static str,
    /// Name shown in the toolbar.
    pub display_name: &'static str,
    /// The world dimensions the tool applies to.
    pub dimensions: &'static [&'static str],
    /// The toolbar image: a project asset path such as
    /// `"assets/icons/paint.png"`, as a script icon is given.
    pub icon: &'static str,
    /// Sort order within the toolbar.
    pub order: i32,
    /// The descriptor key of the component a selected node must hold for
    /// the tool to be active, such as `"acacia.render3d.Camera3D"`, or `None`
    /// for a tool that needs no selection.
    pub component_target: Option<&'static str>,
}

/// An action offered on an asset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorAssetAction {
    /// Stable action id.
    pub id: &'static str,
    /// Slash-separated context-menu path.
    pub menu_path: &'static str,
    /// Name shown in the context menu.
    pub display_name: &'static str,
    /// File extensions the action applies to.
    pub extensions: &'static [&'static str],
    /// Icon shown beside the entry.
    pub icon_id: &'static str,
    /// Sort order within the context menu.
    pub order: i32,
    /// The command the action runs, as an `Assets/...` menu item lowers.
    pub command_id: Option<&'static str>,
}

/// A thumbnail provider for an asset kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorAssetPreviewProvider {
    /// Stable provider id.
    pub id: &'static str,
    /// Name shown when the provider is listed.
    pub display_name: &'static str,
    /// Source file extensions the provider renders, for an asset with no data
    /// type.
    pub extensions: &'static [&'static str],
    /// Data types the provider renders. These alone select it for an asset with
    /// a data type, because all of those share the `.acaciadata` extension.
    pub data_types: &'static [&'static str],
    /// Priority among providers claiming the same asset.
    pub order: i32,
}

/// A viewport overlay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorOverlayDescriptor {
    /// Stable overlay id.
    pub id: &'static str,
    /// The title the viewport shows for the overlay.
    pub title: &'static str,
    /// Whether the viewport displays the overlay until the user hides it.
    pub default_display: bool,
}

/// The `ComponentEditor<T>` of a component type.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorComponentEditor {
    /// The edited component's descriptor key.
    pub component_type: &'static str,
    /// The editor's full type name.
    pub editor_type: &'static str,
    /// Whether the editor builds its GUI for several selected nodes.
    pub supports_multi_edit: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorFieldDrawer {
    pub attribute: &'static str,
    pub drawer_type: &'static str,
    /// Whether the drawer builds its GUI for several selected nodes.
    pub supports_multi_edit: bool,
}

/// A build-pipeline processor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorBuildProcessor {
    /// The processor's type name, as the build pipeline reports it.
    pub type_name: &'static str,
    /// Execution order among build processors; lower runs first.
    pub order: i32,
}

/// An asset-pipeline postprocessor declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorAssetPostprocessor {
    /// The postprocessor's type name.
    pub type_name: &'static str,
    /// Execution order among asset postprocessors; lower runs first.
    pub order: i32,
}

/// A function the editor runs at one code or play-mode lifecycle point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorHook {
    /// One of `codeDeinitializing`, `codeUnloading`, `codeLoaded`,
    /// `codeInitializing`, `exitingEditMode`, `exitingPlayMode`,
    /// `enteringEditMode`.
    pub kind: &'static str,
    /// The declaring module path.
    pub type_name: &'static str,
    /// The function name.
    pub method: &'static str,
    /// Order among hooks of the same kind; lower runs first.
    pub order: i32,
}

/// A function that draws gizmos for the nodes carrying one component, in the
/// selection states it names. Several may name one component.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorGizmoDrawer {
    /// The component's stable name, as the nodes' script tables key it.
    pub component: &'static str,
    /// The declaring module path.
    pub type_name: &'static str,
    /// The function name.
    pub method: &'static str,
    /// Whether it draws for a selected node.
    pub selected: bool,
    /// Whether it draws for a node that is not selected.
    pub not_selected: bool,
}

/// A page of the settings window, listed under its path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorSettingsPage {
    /// Slash-separated path the settings window lists the page under.
    pub path: &'static str,
    /// One of `project`, `user`: where the page's values are stored.
    pub scope: &'static str,
    /// Words the settings search matches besides the path.
    pub keywords: &'static [&'static str],
}

/// A graph domain whose schema, connection rule and validation a plugin
/// provides.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorGraphSchema {
    /// The domain's descriptor key, as in `acacia.shader`.
    pub domain: &'static str,
}

/// A graph domain whose live runtime overlay adapter a plugin provides.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorGraphLiveAdapter {
    /// The domain's descriptor key, as in `acacia.shader`.
    pub domain: &'static str,
}

/// A graph domain whose inline node preview provider a plugin provides.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorGraphNodePreviewProvider {
    /// The domain's descriptor key, as in `acacia.shader`.
    pub domain: &'static str,
}

/// The distributed slice of editor declarations this binary's Rust plugins
/// contribute, the editor twin of
/// [`crate::export::SCRIPT_RECORD_BUILDERS`].
///
/// The element is a declaration *value*, not a builder function pointer:
/// unlike a script record - whose callback slots come from autoref probes that
/// cannot be `const`-evaluated - an editor declaration is `const` data all the
/// way down, so there is nothing to defer to runtime.
///
/// Link order is not defined, so a reader must sort before it emits anything
/// order-sensitive.
#[distributed_slice]
pub static EDITOR_DECLARATIONS: [EditorDeclaration] = [..];

/// Executable registration emitted beside its declaration by an attribute.
/// The host never reads function pointers from a game image.
#[doc(hidden)]
pub struct EditorCallback {
    pub plugin: &'static str,
    pub order: i32,
    pub kind: &'static str,
    pub type_name: &'static str,
    pub method: &'static str,
    pub invoke: fn(&str) -> Result<alloc::string::String, alloc::string::String>,
}

#[distributed_slice]
#[doc(hidden)]
pub static EDITOR_CALLBACKS: [EditorCallback] = [..];
