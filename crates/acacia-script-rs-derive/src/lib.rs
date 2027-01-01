//! Author-facing macros for Rust plugins: `#[script]`, `#[data]`, and the
//! editor declaration attributes.
//!
//! This is the surface game code actually touches. It emits *no* runtime types
//! of its own - every path it generates funnels through the script API's
//! `__private` module, so a game depends only on the `acacia` facade (and never
//! directly on `linkme` or the ABI internals). A crate that names the facade
//! reaches the module as `::acacia::__private::script`; any other crate names
//! `::acacia_script_rs::__private` itself (`paths`).
//!
//! # `#[script]`
//!
//! An attribute on a `Default`-constructible struct. It leaves the struct
//! otherwise untouched (only stripping any `#[field]` markers) and:
//!
//! - Derives the script's identity name as `<crate>::<TypeIdent>` from
//!   `CARGO_CRATE_NAME` and the struct identifier - names are never authored.
//! - Auto-registers the type into a `linkme` distributed slice, so there is no
//!   manual type list to maintain and no forgotten-registration failure mode.
//! - Detects, via autoref-specialization probes against the eight lifecycle
//!   callback traits, which callbacks the type implements, and emits `Some`
//!   dispatch thunks plus the matching mask bits for exactly those (an
//!   unimplemented callback is `None` with its mask bit clear).
//! - Accepts declared-access grammar
//!   `#[script(access(read(A, B), write(C), resource_read(D), resource_write(E),
//!   event_read(F), call_read(G), call_write(H)))]` and emits the name lists
//!   into the record (host-side resolution happens at registration; all-empty
//!   is the default: an *exclusive* script). `event_read` has no
//!   `event_write` counterpart - a script publishes with `Events::send` only
//!   from world-exclusive callbacks. `call_read` and `call_write` name script
//!   call types, such as `Physics3D`, whose `CallAccess` claims the expansion
//!   folds into the lists in `const` evaluation, so the record holds names
//!   alone.
//! - Accepts `#[script(requires(A, B))]`, the scripts and engine components the
//!   script needs on its entity, and records each type's component name.
//!   Attaching the script adds whichever of them the entity lacks, with their
//!   defaults.
//!
//! # `#[data]`
//!
//! An argument-free attribute on a `Default`-constructible data-asset struct.
//! Like `#[script]`, it derives the type name, strips and publishes `#[field]`
//! members in declaration order, emits authored-field deserialization and
//! baked defaults, and auto-registers the type. The expansion implements
//! `Resource` and `Asset`; `Asset::TYPE_NAME` is the catalog id
//! `<crate>.<ascii-lowercased TypeIdent>`. It does not implement `Component` or
//! emit script access, scheduling, callback, or dispatch machinery.
//!
//! # `#[inspector_attribute]`
//!
//! An argument-free attribute on a non-generic struct: a field attribute of
//! the project's own, the twin of a C# `InspectorAttribute` subclass. Its
//! fields are the attribute's arguments, of bool, integer, float or
//! `&'static str` type. `#[field(inspector = RangeSlider { max: 90.0 })]` puts
//! it on a field: the field's descriptor carries it under the type's derived
//! `<crate>::<TypeIdent>` name, with the fields the literal gives.
//!
//! # Editor declarations
//!
//! `#[on_code_loaded]` and the other hook attributes, `#[menu_item(..)]` and
//! `#[shortcut(..)]` go on a function that takes nothing and returns nothing.
//! `#[draw_gizmo(T, selected)]` goes on a function that takes a
//! `GizmoTarget<T>` and a `GizmoType`. They append `'static` entries to
//! `acacia_script_rs::__private::EDITOR_DECLARATIONS`.
//! `#[overlay(..)]` and `#[settings_page(..)]` go on a non-generic type and
//! append its viewport overlay or settings page the same way.

extern crate proc_macro;

use proc_macro::TokenStream;

mod editor;
mod route;
mod syn_ext;

/// Declare a safe, non-generic function as a route the editor lists and runs.
///
/// The name starts with its owner and its scope, which is one of `launcher`,
/// `project`, `session` and `window`:
/// `#[route("MyStudio.Editor.Session.ExportLevels", scope = "session")]`.
/// `kind` is `"mutation"` unless it says `"query"`, `agent = false` keeps
/// agents from listing or running the route, and `description` says what the
/// route does.
///
/// ```compile_fail
/// use acacia_script_rs_derive::route;
/// #[route("MyStudio.Project.ExportLevels", scope = "session")]
/// fn name_of_another_scope() {}
/// ```
#[proc_macro_attribute]
pub fn route(attr: TokenStream, item: TokenStream) -> TokenStream {
    route::route(attr.into(), item.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Describe a type that a route takes or returns in the route's schemas.
#[proc_macro_derive(RouteSchema, attributes(serde, schemars))]
pub fn route_schema(item: TokenStream) -> TokenStream {
    route::schema(item.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}
mod editor_inspectors;
mod editor_panels;

#[proc_macro_attribute]
pub fn component_editor(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_inspectors::expand(attr.into(), item.into(), false).into()
}

#[proc_macro_attribute]
pub fn custom_field_drawer(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_inspectors::expand(attr.into(), item.into(), true).into()
}

#[proc_macro_attribute]
pub fn field_drawer(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_inspectors::field_drawer(attr.into(), item.into()).into()
}
mod behavior;
mod editor_runtime;
mod editor_types;
mod editor_windows;
mod emit;
mod inspector_attribute;
mod options;
mod parse;
mod paths;
mod project_settings;
mod script_methods;
mod serializable;

use parse::{DataInput, ScriptInput};

/// Mark a struct as a Rust script and auto-register it. See the crate docs for
/// the attribute grammar. Requires `Default`; names are derived, not authored.
#[proc_macro_attribute]
pub fn script(attr: TokenStream, item: TokenStream) -> TokenStream {
    let attr = proc_macro2::TokenStream::from(attr);
    let item = proc_macro2::TokenStream::from(item);
    match ScriptInput::parse(attr, item) {
        Ok(input) => emit::script(&input).into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Mark a struct as a Rust data-asset type and auto-register it. Takes only
/// `name = "Game.Weapon"`, the canonical name of the managed data class that
/// shares its assets; without it the name is the derived `<crate>::<Ident>`.
/// The asset header is the name's last `.` segment. Requires `Default`,
/// `Send`, `Sync`, and `'static`, but not `Clone`.
#[proc_macro_attribute]
pub fn data(attr: TokenStream, item: TokenStream) -> TokenStream {
    let attr = proc_macro2::TokenStream::from(attr);
    let item = proc_macro2::TokenStream::from(item);
    match DataInput::parse(attr, item) {
        Ok(input) => emit::data(&input).into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// List a script's methods for timeline method-call clips: `#[script_methods]`
/// on an inherent impl whose every method takes `&mut self` or `&self`, at most
/// one `&mut ScriptCtx`, and returns nothing.
#[proc_macro_attribute]
pub fn script_methods(attr: TokenStream, item: TokenStream) -> TokenStream {
    script_methods::expand(attr.into(), item.into()).into()
}

/// Declare the leaves of a behavior brain: `#[behavior_leaves(tasks(Hold))]` on
/// an inherent impl of the brain's leaf state. `#[condition]`, `#[task]` and
/// `#[action]` mark its leaves, functions that take the `AgentBrain` and the
/// `ScriptCtx` and return `bool`, `LayerStatus` and nothing. A leaf is bound
/// under the function's name, or under the one its attribute gives:
/// `#[condition("SeesTarget")]`. `tasks(..)` names the
/// `#[behavior_task_type]`s the brain's graphs can place.
#[proc_macro_attribute]
pub fn behavior_leaves(attr: TokenStream, item: TokenStream) -> TokenStream {
    behavior::leaves(attr.into(), item.into()).into()
}

/// Declare a `BehaviorTask` as a task type graphs can place:
/// `#[behavior_task_type("game.hold")]` on a `Default` and `Clone` struct.
/// `#[field]` marks the configuration a node sets: a `bool`, `i32`, `f32`,
/// `String`, `Option<String>`, `AssetRef`, `u32` identifier or `TaskTarget`. A
/// field a node leaves unset has its `Default` value; `#[field(required)]` must
/// be set, and `#[field(choice)]` holds a `#[serializable]` unit enum.
#[proc_macro_attribute]
pub fn behavior_task_type(attr: TokenStream, item: TokenStream) -> TokenStream {
    behavior::task_type(attr.into(), item.into()).into()
}

/// Give a struct or unit enum a value-tree codec with the managed `[Serializable]`
/// rules: `#[serializable(name = "Game.Inventory", version = 2)]`, with the
/// canonical name `<crate>::<Ident>` when none is given. A field stores under its
/// own name. Types, fields and enum members take `#[formerly_named(..)]`; fields
/// also take `#[non_serialized]` and `#[via_serde]`.
#[proc_macro_attribute]
pub fn serializable(attr: TokenStream, item: TokenStream) -> TokenStream {
    serializable::expand(attr.into(), item.into()).into()
}

/// Declare an inspector attribute: `#[inspector_attribute]` on a non-generic
/// struct whose fields are its arguments. See the crate docs.
#[proc_macro_attribute]
pub fn inspector_attribute(attr: TokenStream, item: TokenStream) -> TokenStream {
    inspector_attribute::expand(attr.into(), item.into()).into()
}

/// Mark a `#[serializable]` struct as an options type and register its schema
/// for persistence discovery, mirroring C#'s `[Options]`.
#[proc_macro_attribute]
pub fn options(attr: TokenStream, item: TokenStream) -> TokenStream {
    options::expand(attr.into(), item.into()).into()
}

/// Mark a `#[data]` struct as a project settings type bound to a settings key,
/// mirroring C#'s `[ProjectSettings("key")]`.
#[proc_macro_attribute]
pub fn project_settings(attr: TokenStream, item: TokenStream) -> TokenStream {
    project_settings::expand(attr.into(), item.into()).into()
}

/// Declare an editor hook macro: the attribute name, the document kind, and
/// the label its errors use.
macro_rules! editor_hook {
    ($(#[$doc:meta])* $name:ident, $kind:literal) => {
        $(#[$doc])*
        #[proc_macro_attribute]
        pub fn $name(attr: TokenStream, item: TokenStream) -> TokenStream {
            editor::hook(
                concat!("#[", stringify!($name), "]"),
                $kind,
                attr.into(),
                item.into(),
            )
            .into()
        }
    };
}

editor_hook!(
    /// Declare a function the editor runs before the old editor code is
    /// disabled for a reload or shutdown. Takes an optional `order = <int>`.
    on_code_deinitializing,
    "codeDeinitializing"
);
editor_hook!(
    /// Declare a function the editor runs after editor objects are disabled,
    /// before the code unloads. Takes an optional `order = <int>`.
    on_code_unloading,
    "codeUnloading"
);
editor_hook!(
    /// Declare a function the editor runs once new editor code is loaded.
    /// Takes an optional `order = <int>`.
    on_code_loaded,
    "codeLoaded"
);
editor_hook!(
    /// Declare a function the editor runs after window fields are restored,
    /// before editor objects are enabled. Takes an optional `order = <int>`.
    on_code_initializing,
    "codeInitializing"
);
editor_hook!(
    /// Declare a function the editor runs when it is about to enter Play.
    /// Takes an optional `order = <int>`.
    on_exiting_edit_mode,
    "exitingEditMode"
);
editor_hook!(
    /// Declare a function the editor runs when it is about to leave Play.
    /// Takes an optional `order = <int>`.
    on_exiting_play_mode,
    "exitingPlayMode"
);
editor_hook!(
    /// Declare a function the editor runs once it is back in edit mode after
    /// Play. Takes an optional `order = <int>`.
    on_entering_edit_mode,
    "enteringEditMode"
);

/// Declare a menu item: `#[menu_item("Tools/Bake", order = 10, shortcut =
/// "Ctrl+Shift+B")]` on a function that takes nothing and returns nothing.
/// It declares the command `menu:<path>` and the menu entry that invokes it;
/// under `Assets/` the entry is an asset action, and under `Create/` a
/// create-menu entry. `Create/` entries also take optional `dimension`
/// (`"general"`, `"2d"`, or `"3d"`) and `components = ["..."]`, which name
/// what the command needs and hide the entry without it; the function itself
/// creates the node.
#[proc_macro_attribute]
pub fn menu_item(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor::menu_item(attr.into(), item.into()).into()
}

/// Declare a gizmo drawer: `#[draw_gizmo(Turret, selected, not_selected)]` on
/// a function that takes a `GizmoTarget<Turret>` and a `GizmoType` and returns
/// nothing. Name `selected`, `not_selected` or both. Several drawers may name
/// one script type.
#[proc_macro_attribute]
pub fn draw_gizmo(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor::draw_gizmo(attr.into(), item.into()).into()
}

/// Declare a viewport overlay: `#[overlay(id = "studio.stats", title = "Stats",
/// default_display = true)]` on a non-generic type. The title defaults to the
/// type's name and `default_display` to `false`.
#[proc_macro_attribute]
pub fn overlay(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_types::overlay(attr.into(), item.into()).into()
}

/// Declare a dockable editor window with `#[editor_window(id = "studio.palette")]`.
#[proc_macro_attribute]
pub fn editor_window(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_types::editor_window(attr.into(), item.into()).into()
}

/// Declare a settings page: `#[settings_page("Project/Acme", scope = "user",
/// keywords = ["acme", "physics"])]` on a non-generic type. The settings window
/// lists it under its path and matches its search against the keywords; the
/// scope defaults to `"project"`.
#[proc_macro_attribute]
pub fn settings_page(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_types::settings_page(attr.into(), item.into()).into()
}

/// Declare a shortcut: `#[shortcut("acme.palette.next", "Tab", context =
/// "acme.palette")]` on a function that takes nothing and returns nothing.
/// It declares the command and the chord that invokes it, only while the
/// `context` window has focus when one is named.
#[proc_macro_attribute]
pub fn shortcut(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor::shortcut(attr.into(), item.into()).into()
}

/// Declare a Default-constructible EditorTool implementation and its callbacks.
///
/// ```compile_fail
/// use acacia_script_rs_derive::editor_tool;
/// #[editor_tool]
/// fn not_an_impl() {}
/// ```
#[proc_macro_attribute]
pub fn editor_tool(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_runtime::tool(attr.into(), item.into()).into()
}

/// Declare a Default-constructible `impl AssetPreviewProvider for Type`:
/// `#[asset_preview_provider("acme.wave", name = "Wave Preview", data_types =
/// ["AudioClip"], extensions = [".wav"], order = 0)]`. Data types choose it for
/// a data asset, because those all share the `.acaciadata` extension, and
/// extensions choose it for a source file. The lowest order wins an asset
/// several providers preview.
#[proc_macro_attribute]
pub fn asset_preview_provider(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_runtime::asset_preview_provider(attr.into(), item.into()).into()
}

/// Declare a graph domain's schema: `#[graph_schema("acacia.shader")]` on a
/// Default-constructible `impl GraphSchemaProvider for Type`. The editor
/// builds the domain's palette, nodes, edges and new assets from the schema
/// and asks the provider about connections and validation.
#[proc_macro_attribute]
pub fn graph_schema(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_runtime::graph_schema(attr.into(), item.into()).into()
}

/// Declare a graph domain's live-state adapter:
/// `#[graph_live_adapter("acacia.shader")]` on a Default-constructible
/// `impl GraphLiveAdapter for Type`.
#[proc_macro_attribute]
pub fn graph_live_adapter(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_runtime::graph_live_adapter(attr.into(), item.into()).into()
}

/// Declare a graph domain's inline node preview provider:
/// `#[graph_node_preview_provider("acacia.shader")]` on a
/// Default-constructible `impl GraphNodePreviewProvider for Type`.
#[proc_macro_attribute]
pub fn graph_node_preview_provider(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_runtime::graph_node_preview_provider(attr.into(), item.into()).into()
}

/// Declare a Default-constructible BuildProcessor implementation.
#[proc_macro_attribute]
pub fn build_processor(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_runtime::processor("BuildProcessor", attr.into(), item.into()).into()
}

/// Declare a Default-constructible AssetPostprocessor implementation.
#[proc_macro_attribute]
pub fn asset_postprocessor(attr: TokenStream, item: TokenStream) -> TokenStream {
    editor_runtime::processor("AssetPostprocessor", attr.into(), item.into()).into()
}

mod editor_window_state;
