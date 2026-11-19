//! Native records shared by the script crates and their linked host.

use alloc::boxed::Box;
use core::any::Any;
use core::mem::{align_of, size_of};

use crate::ctx::{AssetSeam, CommandSeam, PersistenceSeam, ScriptCtx};

/// Fingerprint of the one supported script ABI layout. Change this value when a
/// boundary type changes; the host rejects every other revision.
pub const SCRIPT_ABI_REVISION: u32 = 0x10AD_ED14;

pub type CallbackThunk = fn(&mut dyn Any, &mut ScriptCtx<'_>) -> CallbackStatus;

/// Result of one plugin callback entry point.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallbackStatus(pub u32);

impl CallbackStatus {
    /// The callback returned normally.
    pub const OK: Self = Self(0);

    /// The plugin-side entry guard caught a panic.
    pub const FAULT: Self = Self(1);

    /// Whether the callback returned normally.
    pub fn is_ok(self) -> bool {
        self == Self::OK
    }
}

/// A callback slot: `Some` when the script implements the callback, `None`
/// (a null pointer, via the fn-pointer null niche) when it does not.
pub type OptCallbackThunk = Option<CallbackThunk>;

pub type ConstructThunk = fn() -> Box<dyn Any + Send + Sync>;
pub type DeserializeThunk = fn(&mut dyn Any, &[u8]) -> DeserializeStatus;
pub type RegisterColumnFn = fn(&mut acacia_ecs::World, acacia_ecs::ComponentTypeId, &'static str);

/// Result of a [`DeserializeThunk`] call. `0` is success; the non-zero codes
/// classify a failure without changing the ABI (the struct stays `u32`-sized).
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DeserializeStatus(pub u32);

impl DeserializeStatus {
    /// The authored payload was applied successfully (or there was nothing to
    /// apply). The instance is fully initialized and ready to attach.
    pub const OK: Self = Self(0);

    /// The payload was not a decodable authored-field table (not UTF-8, or not a
    /// valid value table). No fields were applied; the instance keeps its
    /// `Default` values and must not be attached.
    pub const INVALID_PAYLOAD: Self = Self(1);

    /// A specific authored field's value did not match its declared field type
    /// (wrong kind, out of range, non-finite, or wrong arity). The instance is
    /// in a partially-applied state and must not be attached.
    pub const FIELD_TYPE_MISMATCH: Self = Self(2);

    pub const INSTANCE_TYPE_MISMATCH: Self = Self(3);

    /// Whether the status is success.
    pub fn is_ok(self) -> bool {
        self.0 == 0
    }
}

/// One declared-access name: the `'static` UTF-8 name of a component, resource
/// or event stream a script declares access to. An ordinary `&str`, because the
/// record it sits in is ordinary Rust - names are arbitrary UTF-8 and carry
/// their own length, so nothing here is NUL-terminated or NUL-sensitive.
pub type AccessName = &'static str;

/// A declared-access list: the [`AccessName`]s a script declares on one axis.
/// Empty means the script declares no access on this axis. *Every* list empty
/// => an *exclusive* script.
pub type AccessList = &'static [AccessName];

/// The editor-facing *kind* of an authored `#[field]`: the compact tag the
/// derive stamps into each [`FieldMeta`] so the host can recover the field's
/// editor type without reparsing the Rust type. `#[repr(u32)]` because the
/// discriminant is the stable number editor-facing manifests write.
///
/// One variant per supported [`crate::fields::FieldValue`] type. The narrow
/// integers (`i8`/`i16`/`u8`/`u16`) are distinct here so the manifest is exact,
/// even though the editor's field vocabulary widens them to its 32-bit editors.
/// `NodeRef`/`AssetRef` are the two reference kinds: both are
/// authored as an inline id string, so they ride the same field payload path as
/// a `String`, and the host maps them to the editor's node/asset pickers.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldKind {
    /// `bool`.
    Bool = 0,
    /// `i8` (widened to a 32-bit signed editor).
    I8 = 1,
    /// `i16` (widened to a 32-bit signed editor).
    I16 = 2,
    /// `i32`.
    I32 = 3,
    /// `i64`.
    I64 = 4,
    /// `u8` (widened to a 32-bit unsigned editor).
    U8 = 5,
    /// `u16` (widened to a 32-bit unsigned editor).
    U16 = 6,
    /// `u32`.
    U32 = 7,
    /// `u64`.
    U64 = 8,
    /// `f32`.
    F32 = 9,
    /// `f64`.
    F64 = 10,
    /// `char` (authored as a single-character string).
    Char = 11,
    /// `String`.
    String = 12,
    /// `glam::Vec2`.
    Vec2 = 13,
    /// `glam::Vec3`.
    Vec3 = 14,
    /// `glam::Vec4`.
    Vec4 = 15,
    /// `glam::Quat`.
    Quat = 16,
    /// A node reference ([`crate::NodeRef`]): an authored node UUID.
    NodeRef = 17,
    /// An asset reference (`acacia_core::AssetRef<T>`): an authored asset UUID.
    AssetRef = 18,
    /// A `#[serializable]` struct: its members are [`FieldMeta::children`],
    /// authored as a nested table or as literal dotted keys (`stats.hp`).
    Table = 19,
    /// A `#[serializable]` unit enum: authored as one of
    /// [`FieldMeta::variants`] by name.
    Enum = 20,
}

/// The arity of one authored `#[field]`.
///
/// A dictionary is a [`FieldKind::Table`] field whose two
/// [`FieldMeta::children`] are its `Key` and `Value`: it is authored as an
/// array of `{ Key, Value }` rows, the shape C# authors a dictionary in.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldContainer {
    /// One value.
    Single = 0,
    /// A `Vec`: an authored array, in order.
    List = 1,
    /// A `BTreeSet` or `HashSet`: an authored array of distinct elements.
    Set = 2,
    /// A `BTreeMap` or `HashMap`: an authored array of `{ Key, Value }` rows
    /// with distinct keys.
    Dictionary = 3,
}

/// One authored `#[field]`'s metadata: its authored key, its referenced asset
/// catalog type when applicable, its element [`FieldKind`], its arity and its
/// inspector attributes. The derive emits a `static [FieldMeta; N]` per
/// declared type in `#[field]` declaration order; [`ScriptRecord::fields`] or
/// [`DataRecord::fields`] borrows it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FieldMeta {
    pub replication: acacia_scripting_core::ReplicationPolicy,
    /// The field's authored key (the struct member name).
    pub name: &'static str,
    /// The referenced asset type's catalog name, or `None` when this field is
    /// not a [`FieldKind::AssetRef`].
    pub asset_type: Option<&'static str>,
    /// The field's kind - the *element* kind when [`Self::container`] is a
    /// list or set, [`FieldKind::Table`] for a dictionary.
    pub kind: FieldKind,
    /// Whether the field holds one value of [`Self::kind`] or a collection of
    /// them.
    ///
    /// Arity is its own field and not more [`FieldKind`] variants because the
    /// two axes really are independent - element type and arity - and keeping
    /// them independent means every consumer that already maps a kind to an
    /// editor type keeps working, gaining one orthogonal question to ask
    /// instead of a doubled match.
    pub container: FieldContainer,
    /// The field's `#[field(..)]` inspector arguments, in the order written.
    pub attributes: &'static [FieldAttribute],
    /// The keys `#[field(formerly_named(..))]` lists: the field was authored
    /// under these before, and an authored read tries them in this order when
    /// [`Self::name`] is not stored.
    pub former_names: &'static [&'static str],
    /// The members of a [`FieldKind::Table`] field, in declaration order; empty
    /// for every other kind.
    pub children: &'static [FieldMeta],
    /// The declared member names of a [`FieldKind::Enum`] field; empty for
    /// every other kind.
    pub variants: &'static [&'static str],
}

/// One inspector argument of an authored `#[field]`. Nothing at runtime reads
/// it; the editor lowers it into the field's descriptor attribute, the same
/// one the matching C# field attribute gives.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FieldAttribute {
    /// `name = ".."`, C# `[InspectorName]`: the label the inspector shows.
    Name(&'static str),
    /// `order = n`, C# `[InspectorOrder]`: lower sorts first.
    Order(i32),
    /// `tooltip = ".."`, C# `[Tooltip]`.
    Tooltip(&'static str),
    /// `range(min, max)`, C# `[Range]`: the slider bounds, finite with
    /// `min <= max`.
    Range { min: f32, max: f32 },
    /// `group = ".."`, C# `[Group]`: this field opens a labelled group.
    Group(&'static str),
    /// `end_group`, C# `[EndGroup]`: the open group ends after this field.
    EndGroup,
    /// `hide`, C# `[HideInInspector]`: the inspector leaves the field out; it
    /// still serializes.
    Hide,
    /// `file_path` or `file_path = ".."`, C# `[FilePath]`: the field holds a
    /// file path, picked with this filter (empty for any file).
    FilePath(&'static str),
    /// `folder_path`, C# `[DirPath]`: the field holds a folder path.
    FolderPath,
    /// `bitmask(".."..)`, C# `[Bitmask]`: the field is a bitmask with these
    /// bit names; none falls back to the project's layer names.
    Bitmask(&'static [&'static str]),
    /// `inspector = T { .. }`, a C# `InspectorAttribute` subclass: the
    /// attribute type `T` by its [`InspectorAttribute::NAME`], and the fields
    /// the literal gives, in the order written.
    Inspector {
        name: &'static str,
        arguments: &'static [InspectorArgument],
    },
}

/// One argument of a [`FieldAttribute::Inspector`]: a field of the attribute
/// type and the literal it is given.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct InspectorArgument {
    pub name: &'static str,
    pub value: InspectorValue,
}

/// The literal an [`InspectorArgument`] gives.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum InspectorValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(&'static str),
}

/// A field attribute of the project's own, the twin of a C#
/// `InspectorAttribute` subclass. `#[inspector_attribute]` implements it on a
/// struct whose fields are the attribute's arguments, and
/// `#[field(inspector = T { .. })]` puts it on a field.
pub trait InspectorAttribute {
    /// The type's derived `<crate>::<TypeIdent>` name. A field's descriptor
    /// names the attribute `script://Rust/<NAME>`, as a C# one is named
    /// `script://GameAssembly/<FullName>`.
    const NAME: &'static str;
}

impl FieldAttribute {
    /// The `#[field(..)]` argument this attribute is written as.
    pub const fn argument(&self) -> &'static str {
        match self {
            Self::Name(_) => "name",
            Self::Order(_) => "order",
            Self::Tooltip(_) => "tooltip",
            Self::Range { .. } => "range",
            Self::Group(_) => "group",
            Self::EndGroup => "end_group",
            Self::Hide => "hide",
            Self::FilePath(_) => "file_path",
            Self::FolderPath => "folder_path",
            Self::Bitmask(_) => "bitmask",
            Self::Inspector { .. } => "inspector",
        }
    }
}

/// [`LayoutClaim::axis`] value: the claim names an entry of the component
/// `read(..)` list.
pub const CLAIM_AXIS_COMPONENT_READ: usize = 0;
/// [`LayoutClaim::axis`] value: the claim names an entry of the component
/// `write(..)` list.
pub const CLAIM_AXIS_COMPONENT_WRITE: usize = 1;
/// [`LayoutClaim::axis`] value: the claim names an entry of the
/// `resource_read(..)` list.
pub const CLAIM_AXIS_RESOURCE_READ: usize = 2;
/// [`LayoutClaim::axis`] value: the claim names an entry of the
/// `resource_write(..)` list.
pub const CLAIM_AXIS_RESOURCE_WRITE: usize = 3;
/// [`LayoutClaim::axis`] value: the claim names an entry of the
/// `event_read(..)` list.
pub const CLAIM_AXIS_EVENT_READ: usize = 4;
/// One past the highest valid [`LayoutClaim::axis`] value; the host rejects a
/// claim whose axis is not below this.
pub const CLAIM_AXIS_COUNT: usize = 5;

/// One declared-access *layout claim*: the size and alignment the plugin's own
/// compilation graph computed for a type it declared access to, keyed by the
/// declared name and the axis it appears on.
///
/// The access seams hand a script an **erased** address it casts to its own
/// `&R` / `&[E]` / `&mut T`, which is sound only while the plugin and the host
/// compiled the *same* type layout. A claim makes the plugin's half of that
/// assumption explicit and checkable: the derive records
/// `size_of`/`align_of` **in the plugin's graph** for each type named on the
/// resource/event axes, and the host verifies each claim against its own layout
/// for that name when it resolves the script's access - turning "plugin built
/// against different engine sources" from silent memory corruption into a hard
/// boot error. A claim's `name` must appear in the record's access list for
/// `axis`; a claim for an undeclared name is a malformed manifest.
///
/// Matching sizes do not *prove* identical layouts (field order could differ at
/// equal size), so the runtime resolve seams keep their own last-line check;
/// this claim is the cross-boundary half that also covers hand-written
/// manifests.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LayoutClaim {
    /// The declared name the claim is about (must appear in the access list
    /// selected by [`axis`](Self::axis)).
    pub name: AccessName,
    /// Which declared-access list the name is on: one of the `CLAIM_AXIS_*`
    /// constants.
    pub axis: usize,
    /// `size_of` the type in the plugin's compilation graph.
    pub size: usize,
    /// `align_of` the type in the plugin's compilation graph.
    pub align: usize,
}

/// How the editor presents a script: where it sits in the Add Component menu,
/// the documentation page and icon its inspector header shows, and whether a
/// viewport click on a descendant selects its node first. Nothing at runtime
/// reads it; the editor lowers it into the script's component descriptor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScriptPresentation {
    /// The authored `menu` path, `Group/Name` (a group may itself hold `/`);
    /// `None` keeps the type name in the Scripting group.
    pub menu: Option<&'static str>,
    /// Lower sorts first within the menu group; ties break by name.
    pub menu_order: i32,
    /// The script is left out of the menu. It still attaches, serializes and
    /// shows in the inspector.
    pub hide_in_menu: bool,
    /// The script's documentation page, an absolute `http://` or `https://`
    /// URL.
    pub help_url: Option<&'static str>,
    /// An `EditorIcons` name or a project asset path under `assets/`;
    /// `None` uses the default script icon.
    pub icon: Option<&'static str>,
    /// A viewport click on a node under the script's node selects the
    /// script's node first; a second click selects the node clicked.
    pub selection_base: bool,
}

impl ScriptPresentation {
    /// The default presentation: the type name in the Scripting group, order
    /// `0`, no documentation page, the default icon and no selection base.
    pub const NONE: Self = Self {
        menu: None,
        menu_order: 0,
        hide_in_menu: false,
        help_url: None,
        icon: None,
        selection_base: false,
    };
}

/// One script type's complete record. The represented type must be
/// `Send + Sync + 'static`, and its size, alignment, and lifecycle thunks must
/// describe it exactly. The plugin's derive builds one per declared type; the
/// host mirrors each into a [`crate::registry::ScriptTypeEntry`].
#[derive(Clone, Copy, Debug)]
pub struct ScriptRecord {
    /// The derived `<crate>::<TypeIdent>` name.
    pub name: &'static str,
    /// Callback mask bits (an [`acacia_scripting_core::CallbackMask`] value).
    /// Must agree with the `Some`-ness of the eleven thunk slots below.
    pub callback_mask: u16,
    /// The script's execution order: lower runs earlier within a stage, `0` is
    /// the default, negative is allowed. Scripts with equal order run in
    /// ascending script-type-id order. Mirrors the managed per-type
    /// `execution_order`.
    pub execution_order: i32,
    /// `size_of` the script type - blob-column stride.
    pub size: usize,
    /// `align_of` the script type - blob-column alignment.
    pub align: usize,
    /// Default-construct thunk. Always non-null.
    pub construct: ConstructThunk,
    pub behavior: Option<crate::behavior::BehaviorThunk>,
    pub register_column: RegisterColumnFn,
    /// Authored-field deserialize thunk. Always non-null.
    pub deserialize: DeserializeThunk,
    /// `Awake` thunk, if implemented.
    pub awake: OptCallbackThunk,
    /// `OnEnable` thunk, if implemented.
    pub on_enable: OptCallbackThunk,
    /// `Start` thunk, if implemented.
    pub start: OptCallbackThunk,
    /// `Update` thunk, if implemented.
    pub update: OptCallbackThunk,
    /// `FixedUpdate` thunk, if implemented.
    pub fixed_update: OptCallbackThunk,
    /// `LateUpdate` thunk, if implemented.
    pub late_update: OptCallbackThunk,
    /// `OnDisable` thunk, if implemented.
    pub on_disable: OptCallbackThunk,
    /// `OnDestroy` thunk, if implemented.
    pub on_destroy: OptCallbackThunk,
    /// `OnApplicationQuit` thunk, if implemented.
    pub on_application_quit: OptCallbackThunk,
    /// `OnApplicationFocusGained` thunk, if implemented.
    pub on_application_focus_gained: OptCallbackThunk,
    /// `OnApplicationFocusLost` thunk, if implemented.
    pub on_application_focus_lost: OptCallbackThunk,
    pub network_type_id: u64,
    pub rpc_methods: &'static [crate::rpc::ScriptRpcMethod],
    pub invoke_rpc: Option<crate::rpc::RpcThunk>,
    /// Methods a timeline method-call clip may fire, in ordinal order.
    pub methods: &'static [&'static str],
    pub invoke_method: Option<crate::methods::MethodThunk>,
    /// Components the script declares it reads.
    pub component_reads: AccessList,
    /// Components the script declares it writes.
    pub component_writes: AccessList,
    /// Resources the script declares it reads.
    pub resource_reads: AccessList,
    /// Resources the script declares it writes.
    pub resource_writes: AccessList,
    /// Event streams the script declares it reads. Read-only by design: a script
    /// observes engine events, it does not publish them, so there is no matching
    /// write list.
    pub event_reads: AccessList,
    /// The script's authored-field metadata, in `#[field]` declaration order
    /// (empty when the script declares none).
    pub fields: &'static [FieldMeta],
    pub field_access: Option<crate::field_access::ScriptFieldAccess>,
    /// The script's authored-field *defaults*: an AVAL table payload (the same
    /// encoding the deserialize thunk consumes) whose keys are the script's
    /// `#[field]` names and whose values render the type's `Default`. Empty
    /// when the script publishes no defaults; the derive publishes an entry for
    /// every `#[field]`. The host decodes and validates the blob at
    /// registration - a key naming no declared field, or a value that fails the
    /// field's own strict reader, is a malformed manifest - and mirrors each
    /// entry into its field metadata for the editor.
    pub field_defaults: &'static [u8],
    /// The script's [`LayoutClaim`]s (empty when it publishes none). The derive
    /// emits one claim per distinct `(axis, name)` on the resource/event axes;
    /// hand-written manifests may also claim component-axis names.
    pub layout_claims: &'static [LayoutClaim],
    /// Where the script sits in the editor's Add Component menu.
    pub presentation: ScriptPresentation,
    /// What the script requires on its entity (`#[script(requires(..))]`):
    /// each entry returns the name a script or engine component registers its
    /// column under. Attaching the script adds whichever the entity lacks.
    pub requires: &'static [fn() -> &'static str],
    /// The script's former `<crate>::<Type>` names
    /// (`#[script(formerly_named(..))]`): a scene storing the script under one
    /// of them attaches this script. Empty when it was never renamed.
    pub former_names: &'static [&'static str],
}

/// Pointer width on the target. Every ABI struct size is pinned as a multiple
/// of this so the assertions hold on 64- and 32-bit targets alike.
const PTR: usize = size_of::<usize>();

// Compile-time ABI drift guard for the `#[repr(C)]` seams and the function
// pointers reached through them. Any accidental field add/remove/reorder that
// changes a seam's size fails the build loudly, here, rather than corrupting
// the boundary at runtime. Sizes are pinned relative to pointer width so the
// guard is correct on every target (incl. 32-bit wasm). The record types are
// ordinary Rust values whose layout the compiler owns, so they are pinned by
// [`SCRIPT_ABI_REVISION`] alone.
const _: () = {
    // An unimplemented callback costs no more than an implemented one: the
    // fn-pointer null niche keeps `Option` the same size as the thunk itself.
    assert!(size_of::<OptCallbackThunk>() == PTR);
    assert!(size_of::<CallbackThunk>() == PTR);
    assert!(size_of::<ConstructThunk>() == PTR);
    assert!(size_of::<DeserializeThunk>() == PTR);
    assert!(size_of::<CallbackStatus>() == size_of::<u32>());
    assert!(size_of::<DeserializeStatus>() == size_of::<u32>());

    // The command seam a `ScriptCtx` reaches through its `ScriptSeams` is seven
    // function pointers and nothing else: a plugin calling a verb must land in
    // the host's queue, so a silently-reordered or resized seam would be a
    // wrong-slot call. `#[repr(C)]` pins the order; this pins the size.
    assert!(size_of::<CommandSeam>() == 7 * PTR);
    assert!(align_of::<CommandSeam>() == PTR);

    // The asset seam, on the same terms: fourteen function pointers, ordered by
    // `#[repr(C)]`, sized here. A plugin loading an asset must land in the
    // host's handle table, and a wrong-slot call there would hand a script a
    // handle that stands for nothing.
    assert!(size_of::<AssetSeam>() == 14 * PTR);
    assert!(align_of::<AssetSeam>() == PTR);

    // The persistence seam, on the same terms: eight function pointers. A
    // plugin writing a save must land in the host's store.
    assert!(size_of::<PersistenceSeam>() == 8 * PTR);
    assert!(align_of::<PersistenceSeam>() == PTR);
};

/// One data-asset type's complete manifest record: everything the host needs to
/// materialize an instance of a plugin-declared data type from its authored
/// payload. The represented type must be `Send + Sync + 'static`, and its size,
/// alignment and thunks must describe it exactly; the plugin's `#[data]`
/// derive builds these beside its [`ScriptRecord`](ScriptRecord)s.
///
/// This is the data-relevant *subset* of
/// [`ScriptRecord`](ScriptRecord), and deliberately no more. A data type
/// is never attached to a node and never dispatched, so it carries no callback
/// slots and no mask to keep honest with them; it never runs inside a stage, so
/// it has no execution order, no declared component/resource/event access and
/// no [`LayoutClaim`](LayoutClaim)s to verify; and it is never a blob
/// column that prototype instantiation deep-copies, so it needs no clone thunk.
/// What is left is the whole path from a file to a value: default-construct,
/// overlay the authored payload, drop.
#[derive(Clone, Copy, Debug)]
pub struct DataRecord {
    /// The derived `<crate>::<TypeIdent>` name.
    pub name: &'static str,
    /// `size_of` the data type - the storage one instance occupies.
    pub size: usize,
    /// `align_of` the data type - the alignment that storage must have.
    pub align: usize,
    /// Default-construct thunk. Always non-null.
    pub construct: ConstructThunk,
    /// Authored-field deserialize thunk: applies one authored payload onto a
    /// constructed instance. Always non-null.
    pub deserialize: DeserializeThunk,
    /// The type's authored-field metadata, in `#[field]` declaration order
    /// (empty when the type declares none).
    pub fields: &'static [FieldMeta],
    /// The type's authored-field *defaults*: an AVAL table payload (the same
    /// encoding the deserialize thunk consumes) whose keys are the type's
    /// `#[field]` names and whose values render its `Default`. Empty when no
    /// defaults are published. The host decodes and validates the blob at
    /// registration and mirrors each entry into its field metadata, so the
    /// editor can show an unauthored field's real default.
    pub field_defaults: &'static [u8],
}

#[cfg(test)]
#[path = "../tests/registry/records/mod.rs"]
mod tests;
