//! The checks and writes behind every material override call, the binding
//! layouts they are checked against, and the system that judges held writes.

use acacia_core::engine::EntityBits;
use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Entity, MaterialPipelineKind, RemovalPolicy, TextureRef};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{ChangeRead, ChangeReader, ComponentTypeId, MutRef, Resource, World};
use acacia_render::material::{MaterialBindingLayout, MaterialLayoutError, MaterialPropertyKind};

use crate::components::{BillboardRenderer, MaterialId, MeshRenderer};
use crate::decal::Decal;
use crate::material_overrides::material_property_keys::BUILTIN_MATERIAL_LAYOUTS;
use crate::material_overrides::{MaterialOverrideError, MaterialOverrides, MaterialPropertyKey};

/// The most entries one override set holds.
pub const MAX_MATERIAL_OVERRIDES: usize = 64;

/// The engine side of [`MaterialOverrides`]: its entries, each with the
/// layout it was checked against.
#[derive(Clone, Debug, Default)]
pub struct MaterialOverridesState {
    /// Few entries, searched linearly.
    entries: Vec<MaterialOverrideEntry>,
}

impl MaterialOverridesState {
    pub fn of(overrides: &MaterialOverrides) -> &Self {
        &overrides.state
    }

    pub fn of_mut(overrides: &mut MaterialOverrides) -> &mut Self {
        &mut overrides.state
    }

    /// The entries, in the order they were first set.
    pub fn entries(&self) -> &[MaterialOverrideEntry] {
        &self.entries
    }

    /// The value set for `key`, if any.
    pub fn value(&self, key: MaterialPropertyKey) -> Option<MaterialOverrideValue> {
        self.entries
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| entry.value)
    }

    /// The entries drawn for a material whose layout has `signature`: all of
    /// them once each was checked against it, none while one was not.
    pub fn drawn_entries(&self, signature: u64) -> &[MaterialOverrideEntry] {
        if self.entries.iter().all(|entry| entry.signature == Some(signature)) {
            &self.entries
        } else {
            &[]
        }
    }
}

/// One override: a property key and the value drawn for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialOverrideEntry {
    key: MaterialPropertyKey,
    value: MaterialOverrideValue,
    signature: Option<u64>,
}

impl MaterialOverrideEntry {
    pub fn key(&self) -> MaterialPropertyKey {
        self.key
    }

    pub fn value(&self) -> MaterialOverrideValue {
        self.value
    }

    /// The signature of the layout the entry was checked against, or `None`
    /// while it is held for a material that has not loaded.
    pub fn signature(&self) -> Option<u64> {
        self.signature
    }

    /// Whether the entry was checked against another layout than the one with
    /// `signature`, so it belongs to a material the renderer drew before.
    fn is_stale(&self, signature: Option<u64>) -> bool {
        matches!((self.signature, signature), (Some(checked), Some(seen)) if checked != seen)
    }
}

/// The value of one override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialOverrideValue {
    /// Packed as `MaterialPropertyKind::pack_uniform_words` packs it, with
    /// the words past the kind's count zero.
    Uniform {
        kind: MaterialPropertyKind,
        words: [u32; 4],
    },
    Texture(TextureRef),
}

impl MaterialOverrideValue {
    pub fn kind(&self) -> MaterialPropertyKind {
        match self {
            Self::Uniform { kind, .. } => *kind,
            Self::Texture(_) => MaterialPropertyKind::Texture,
        }
    }
}

/// The raw hash a key carries, for the C ABI and the tween wire.
pub const fn material_property_key_bits(key: MaterialPropertyKey) -> u64 {
    key.bits()
}

/// The key a raw hash names.
pub const fn material_property_key_from_bits(bits: u64) -> MaterialPropertyKey {
    MaterialPropertyKey::from_bits(bits)
}

/// The material of the one renderer `entity` carries.
pub fn renderer_material(
    mesh: Option<&MeshRenderer>,
    billboard: Option<&BillboardRenderer>,
    decal: Option<&Decal>,
) -> Result<MaterialId, MaterialOverrideError> {
    match (mesh, billboard, decal) {
        (Some(mesh), None, None) => Ok(mesh.material()),
        (None, Some(billboard), None) => Ok(billboard.material()),
        (None, None, Some(decal)) => Ok(MaterialId(decal.material())),
        (None, None, None) => Err(MaterialOverrideError::MissingRenderer),
        _ => Err(MaterialOverrideError::SeveralRenderers),
    }
}

/// What a write learned of the renderer material's layout: its signature,
/// or `None` when the material has not loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyCheck {
    signature: Option<u64>,
}

impl PropertyCheck {
    pub fn signature(&self) -> Option<u64> {
        self.signature
    }
}

/// Check `key` and `kind` against the layout of `material`, when it is known.
pub fn property_check(
    layouts: &MaterialBindingLayouts,
    material: MaterialId,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
) -> Result<PropertyCheck, MaterialOverrideError> {
    let Some(layout) = layouts.layout(material) else {
        return Ok(PropertyCheck { signature: None });
    };
    check_layout_kind(layout, key, kind)?;
    Ok(PropertyCheck {
        signature: Some(layout.signature()),
    })
}

fn check_layout_kind(
    layout: &MaterialBindingLayout,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
) -> Result<(), MaterialOverrideError> {
    let found = layout.property(key.bits()).map_err(|error| match error {
        MaterialLayoutError::UnknownProperty { .. } => MaterialOverrideError::UnknownProperty { key },
        MaterialLayoutError::PropertyKeyCollision { .. } => MaterialOverrideError::PropertyKeyCollision { key },
    })?;
    if found != kind {
        return Err(MaterialOverrideError::PropertyKindMismatch { key });
    }
    Ok(())
}

/// A checked write, ready for [`apply_set`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialOverrideWrite {
    key: MaterialPropertyKey,
    value: MaterialOverrideValue,
    signature: Option<u64>,
}

/// Check a uniform write of `kind` with `words` packed as
/// `MaterialPropertyKind::pack_uniform_words` packs them.
pub fn check_set_uniform(
    current: &MaterialOverrides,
    property: PropertyCheck,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
    words: [u32; 4],
) -> Result<MaterialOverrideWrite, MaterialOverrideError> {
    let count = kind
        .uniform_word_count()
        .ok_or(MaterialOverrideError::PropertyKindMismatch { key })?;
    let mut packed = [0; 4];
    packed[..count].copy_from_slice(&words[..count]);
    match kind {
        MaterialPropertyKind::Float
        | MaterialPropertyKind::Vec2
        | MaterialPropertyKind::Vec3
        | MaterialPropertyKind::Vec4
        | MaterialPropertyKind::Color => {
            if packed[..count].iter().any(|word| !f32::from_bits(*word).is_finite()) {
                return Err(MaterialOverrideError::NotFinite { key });
            }
        }
        MaterialPropertyKind::Bool => packed[0] = u32::from(packed[0] != 0),
        MaterialPropertyKind::Int | MaterialPropertyKind::UInt | MaterialPropertyKind::Texture => {}
    }
    check_write(
        current,
        property,
        key,
        MaterialOverrideValue::Uniform { kind, words: packed },
    )
}

/// Check a texture write.
pub fn check_set_texture(
    current: &MaterialOverrides,
    property: PropertyCheck,
    key: MaterialPropertyKey,
    texture: TextureRef,
) -> Result<MaterialOverrideWrite, MaterialOverrideError> {
    if texture.is_nil() {
        return Err(MaterialOverrideError::NilTexture { key });
    }
    check_write(current, property, key, MaterialOverrideValue::Texture(texture))
}

fn check_write(
    current: &MaterialOverrides,
    property: PropertyCheck,
    key: MaterialPropertyKey,
    value: MaterialOverrideValue,
) -> Result<MaterialOverrideWrite, MaterialOverrideError> {
    let entries = current.state.entries.iter();
    let mut kept = entries.filter(|entry| !entry.is_stale(property.signature));
    if kept.clone().count() >= MAX_MATERIAL_OVERRIDES && !kept.any(|entry| entry.key == key) {
        return Err(MaterialOverrideError::TooManyOverrides);
    }
    Ok(MaterialOverrideWrite {
        key,
        value,
        signature: property.signature,
    })
}

/// Replace the entry for the write's key or add one. Entries checked against
/// another layout than the write saw go first.
pub fn apply_set(target: &mut MaterialOverrides, write: MaterialOverrideWrite) {
    let MaterialOverrideWrite { key, value, signature } = write;
    let entries = &mut target.state.entries;
    entries.retain(|entry| !entry.is_stale(signature));
    let written = MaterialOverrideEntry { key, value, signature };
    match entries.iter_mut().find(|entry| entry.key == key) {
        Some(entry) => *entry = written,
        None => entries.push(written),
    }
}

/// Remove the entry for `key`, if one is set.
pub fn apply_clear(target: &mut MaterialOverrides, key: MaterialPropertyKey) {
    target.state.entries.retain(|entry| entry.key != key);
}

/// Remove every entry, keeping the set's capacity.
pub fn apply_clear_all(target: &mut MaterialOverrides) {
    target.state.entries.clear();
}

/// Make room for `additional` more entries, so the writes that follow
/// allocate nothing.
pub fn reserve_entries(target: &mut MaterialOverrides, additional: usize) {
    target.state.entries.reserve(additional);
}

/// The override of `kind` set for `key`, when it is drawn: a value held for
/// a material that has not loaded is returned too, and one left from
/// another material is not.
pub fn override_value(
    current: &MaterialOverrides,
    property: PropertyCheck,
    key: MaterialPropertyKey,
    kind: MaterialPropertyKind,
) -> Result<Option<MaterialOverrideValue>, MaterialOverrideError> {
    let mut entries = current.state.entries.iter();
    match entries.find(|entry| entry.key == key && !entry.is_stale(property.signature)) {
        Some(entry) if entry.value.kind() != kind => Err(MaterialOverrideError::PropertyKindMismatch { key }),
        entry => Ok(entry.map(|entry| entry.value)),
    }
}

/// The binding layout of every material in a store, and each material's own
/// uniform values: what a write is checked against and what a tween starts
/// from.
pub struct MaterialBindingLayouts {
    materials: HashMap<MaterialId, PublishedMaterial>,
    layouts: HashMap<u64, MaterialBindingLayout>,
    builtin: [u64; 4],
}

struct PublishedMaterial {
    signature: u64,
    /// The material's own value of each layout row; zero for textures.
    values: Vec<[u32; 4]>,
}

impl Resource for MaterialBindingLayouts {}

impl Default for MaterialBindingLayouts {
    fn default() -> Self {
        Self::new()
    }
}

fn builtin_index(kind: MaterialPipelineKind) -> usize {
    match kind {
        MaterialPipelineKind::Unlit => 0,
        MaterialPipelineKind::Lit => 1,
        MaterialPipelineKind::Pbr => 2,
        MaterialPipelineKind::Stylized => 3,
    }
}

impl MaterialBindingLayouts {
    /// The layouts of the four built-in kinds, with no material published.
    pub fn new() -> Self {
        let mut layouts = HashMap::new();
        let mut builtin = [0; 4];
        for (kind, domain, rows) in BUILTIN_MATERIAL_LAYOUTS {
            let layout = MaterialBindingLayout::from_rows(domain, rows);
            builtin[builtin_index(*kind)] = layout.signature();
            layouts.insert(layout.signature(), layout);
        }
        Self {
            materials: HashMap::new(),
            layouts,
            builtin,
        }
    }

    /// The layout of the built-in kind `kind`.
    pub fn builtin_layout(&self, kind: MaterialPipelineKind) -> &MaterialBindingLayout {
        &self.layouts[&self.builtin[builtin_index(kind)]]
    }

    /// The layout of `material`, once a store holds it.
    pub fn layout(&self, material: MaterialId) -> Option<&MaterialBindingLayout> {
        let published = self.materials.get(&material)?;
        self.layouts.get(&published.signature)
    }

    /// The material's own packed value of the uniform property `key`.
    pub fn material_value(&self, material: MaterialId, key: MaterialPropertyKey) -> Option<[u32; 4]> {
        let published = self.materials.get(&material)?;
        let layout = self.layouts.get(&published.signature)?;
        if layout.property(key.bits()).ok()? == MaterialPropertyKind::Texture {
            return None;
        }
        published.values.get(layout.row(key.bits()).ok()?).copied()
    }

    /// Publish `material` as a material of the built-in kind `kind`, with the
    /// value `value` gives for each row.
    pub fn publish_builtin(
        &mut self,
        material: MaterialId,
        kind: MaterialPipelineKind,
        value: impl FnMut(MaterialPropertyKey, MaterialPropertyKind) -> [u32; 4],
    ) {
        let signature = self.builtin[builtin_index(kind)];
        self.publish_signature(material, signature, value);
    }

    /// Publish `material` with `layout`, with the value `value` gives for
    /// each row.
    pub fn publish(
        &mut self,
        material: MaterialId,
        layout: MaterialBindingLayout,
        value: impl FnMut(MaterialPropertyKey, MaterialPropertyKind) -> [u32; 4],
    ) {
        let signature = layout.signature();
        self.layouts.entry(signature).or_insert(layout);
        self.publish_signature(material, signature, value);
    }

    fn publish_signature(
        &mut self,
        material: MaterialId,
        signature: u64,
        mut value: impl FnMut(MaterialPropertyKey, MaterialPropertyKind) -> [u32; 4],
    ) {
        let layout = &self.layouts[&signature];
        let mut values = vec![[0; 4]; layout.row_count()];
        for (key, kind, row) in layout.properties() {
            if kind != MaterialPropertyKind::Texture {
                values[row] = value(MaterialPropertyKey::from_bits(key), kind);
            }
        }
        self.materials.insert(material, PublishedMaterial { signature, values });
    }

    /// Drop every material `keep` refuses, then every layout no material
    /// uses, but the built-in ones.
    pub fn retain(&mut self, mut keep: impl FnMut(MaterialId) -> bool) {
        self.materials.retain(|material, _| keep(*material));
        let builtin = self.builtin;
        let materials = &self.materials;
        self.layouts.retain(|signature, _| {
            builtin.contains(signature) || materials.values().any(|published| published.signature == *signature)
        });
    }

    /// How many materials are published.
    pub fn material_count(&self) -> usize {
        self.materials.len()
    }

    /// How many layouts are held, the built-in ones included.
    pub fn layout_count(&self) -> usize {
        self.layouts.len()
    }
}

/// Entities that lost a renderer, gathered by removal hooks for the next
/// bind.
#[derive(Default)]
pub struct MaterialOverrideRemovals {
    entities: Vec<Entity>,
}

impl Resource for MaterialOverrideRemovals {}

/// The entities whose override set is not empty, kept by
/// `bind_material_overrides` from changed sets and removals. It counts as
/// changed in a frame that changed a set or removed a renderer, and in no
/// other.
#[derive(Default)]
pub struct MaterialOverrideIndex {
    entities: Vec<Entity>,
    reader: ChangeReader,
    revision: u64,
}

impl Resource for MaterialOverrideIndex {}

impl MaterialOverrideIndex {
    /// The entities with a non-empty set after the last bind, in entity order.
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// Monotonic revision bumped whenever [`bind_material_overrides`] adds,
    /// drops, or rebinds any entity in the index.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

/// Register [`MaterialOverrides`] as required by every renderer that names
/// a material, with the hooks that report a renderer's removal and the
/// resources the bind reads.
pub fn install_material_overrides(world: &mut World) {
    if world.get_resource::<MaterialOverrideIndex>().is_some() {
        return;
    }
    world.insert_resource(MaterialOverrideIndex::default());
    world.insert_resource(MaterialOverrideRemovals::default());
    if world.get_resource::<MaterialBindingLayouts>().is_none() {
        world.insert_resource(MaterialBindingLayouts::new());
    }
    world.register_component::<MaterialOverrides>("MaterialOverrides");
    for type_id in renderer_types() {
        let mut registry = world.component_registry_mut();
        let added = registry.add_required::<MaterialOverrides>(type_id, "MaterialOverrides", RemovalPolicy::Prevent);
        assert!(
            added,
            "a renderer that names a material requires MaterialOverrides once"
        );
        world.on_remove(
            type_id,
            ComponentHook {
                label: "material_override_removal",
                callback: Arc::new(|world, entity| {
                    if let Some(mut removals) = world.get_resource_mut::<MaterialOverrideRemovals>() {
                        removals.entities.push(entity);
                    }
                }),
            },
        );
    }
    world.component_registry_mut().rebuild_required_by();
}

fn renderer_types() -> [ComponentTypeId; 3] {
    [
        ComponentTypeId::of::<MeshRenderer>(),
        ComponentTypeId::of::<BillboardRenderer>(),
        ComponentTypeId::of::<Decal>(),
    ]
}

/// The material of the one renderer `entity` carries in `world`.
pub fn world_renderer_material(world: &World, entity: Entity) -> Result<MaterialId, MaterialOverrideError> {
    let mesh = world.get_component::<MeshRenderer>(entity);
    let billboard = world.get_component::<BillboardRenderer>(entity);
    let decal = world.get_component::<Decal>(entity);
    renderer_material(mesh.as_deref(), billboard.as_deref(), decal.as_deref())
}

/// PreRender system, after the material stores sync and before draw lists
/// are collected: once a renderer's material has loaded, judge the writes
/// held for it and remove the entries checked against another layout; drop
/// the set of an entity left with no renderer. It visits the entities whose
/// set changed or whose renderer went, and those whose set is not empty.
pub fn bind_material_overrides(world: &mut World) {
    world.resource_scope::<MaterialOverrideIndex, _>(|world, mut index| {
        let read = world.change_read(&index.reader);
        let joined = join_changed_sets(world, &mut index, read);
        let mut changed = joined;
        world.resource_scope::<MaterialBindingLayouts, _>(|world, layouts| {
            let mut bind = |entity: &Entity| {
                let (keep, mutated) = bind_entity(world, &layouts, *entity);
                if !keep || mutated {
                    changed = true;
                }
                keep
            };
            if let Some(first) = index.entities.iter().position(|entity| !bind(entity)) {
                let rest = index.entities.split_off(first);
                index.entities.extend(rest.into_iter().skip(1).filter(bind));
            }
        });
        if changed {
            index.revision = index.revision.wrapping_add(1);
        }
        // Past what the bind wrote itself, so the next one does not visit it.
        let through = world.change_cursor();
        if joined || through != read.through() {
            index.reader.advance_to(through);
        }
    });
}

/// Add the entities whose set `read` reports changed and those that lost a
/// renderer to the index, each once and in entity order; whether there were
/// any.
fn join_changed_sets(world: &mut World, index: &mut MutRef<'_, MaterialOverrideIndex>, read: ChangeRead) -> bool {
    let known = index.entities.len();
    {
        let mut changed = world
            .iter_component_changes_by_id(ComponentTypeId::of::<MaterialOverrides>(), read)
            .map(|change| change.entity)
            .peekable();
        if changed.peek().is_some() {
            index.entities.extend(changed);
        }
    }
    if let Some(mut removals) = world.get_resource_mut::<MaterialOverrideRemovals>()
        && !removals.entities.is_empty()
    {
        index.entities.append(&mut removals.entities);
    }
    let joined = index.entities.len() != known;
    if joined {
        index
            .entities
            .sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
        index.entities.dedup();
    }
    joined
}

/// Bind one entity's set; returns `(kept, mutated)`.
fn bind_entity(world: &mut World, layouts: &MaterialBindingLayouts, entity: Entity) -> (bool, bool) {
    if !world.is_alive(entity) {
        return (false, false);
    }
    let material = match world_renderer_material(world, entity) {
        Ok(material) => Some(material),
        Err(MaterialOverrideError::MissingRenderer) => {
            world.remove_component::<MaterialOverrides>(entity);
            return (false, true);
        }
        Err(_) => None,
    };
    let Some(overrides) = world.read_component::<MaterialOverrides>(entity) else {
        return (false, false);
    };
    let state = &overrides.state;
    if state.entries.is_empty() {
        return (false, false);
    }
    let Some(layout) = material.and_then(|material| layouts.layout(material)) else {
        return (true, false);
    };
    let signature = Some(layout.signature());
    if state.entries.iter().all(|entry| entry.signature == signature) {
        return (true, false);
    }
    let Some(mut overrides) = world.get_component_mut::<MaterialOverrides>(entity) else {
        return (false, false);
    };
    let entries = &mut overrides.state.entries;
    entries.retain_mut(|entry| {
        if entry.signature.is_some() {
            return entry.signature == signature;
        }
        entry.signature = signature;
        check_layout_kind(layout, entry.key, entry.value.kind())
            .inspect_err(|error| {
                tracing::warn!(?entity, %error, "dropped a material override its material does not take");
            })
            .is_ok()
    });
    (!entries.is_empty(), true)
}
