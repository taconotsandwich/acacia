//! The checks and writes behind every material override call, the binding
//! layouts they are checked against, and the system that judges held writes.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Entity, MaterialPipelineKind, RemovalPolicy, TextureRef};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{ChangeReader, ComponentTypeId, Resource, World};
use acacia_render::material::{MaterialBindingLayout, MaterialLayoutError, MaterialPropertyKind};

use crate::components::{BillboardRenderer, MaterialId, MeshRenderer};
use crate::decal::Decal;
use crate::material_overrides::material_property_keys::BUILTIN_MATERIAL_LAYOUTS;
use crate::material_overrides::{MaterialOverrideError, MaterialOverrides, MaterialPropertyKey};

/// The most entries one override set holds.
pub const MAX_MATERIAL_OVERRIDES: usize = 64;

/// The engine side of [`MaterialOverrides`]: the layout its entries were
/// checked against and the entries themselves.
#[derive(Clone, Debug, Default)]
pub struct MaterialOverridesState {
    /// The signature of the layout the entries were checked against; `None`
    /// until the renderer's material has a known layout.
    binding_signature: Option<u64>,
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

    /// The signature of the layout the entries were checked against, or
    /// `None` while they wait for the material's layout.
    pub fn binding_signature(&self) -> Option<u64> {
        self.binding_signature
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
    /// them when the set is bound to it, none otherwise.
    pub fn drawn_entries(&self, signature: u64) -> &[MaterialOverrideEntry] {
        if self.binding_signature == Some(signature) {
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
}

impl MaterialOverrideEntry {
    pub fn key(&self) -> MaterialPropertyKey {
        self.key
    }

    pub fn value(&self) -> MaterialOverrideValue {
        self.value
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
    let state = &current.state;
    let stale = is_stale(state, property.signature);
    let present = state.entries.iter().any(|entry| entry.key == key);
    if !stale && !present && state.entries.len() >= MAX_MATERIAL_OVERRIDES {
        return Err(MaterialOverrideError::TooManyOverrides);
    }
    Ok(MaterialOverrideWrite {
        key,
        value,
        signature: property.signature,
    })
}

/// Whether a set bound to one layout saw a write checked against another:
/// the renderer's material changed.
fn is_stale(state: &MaterialOverridesState, signature: Option<u64>) -> bool {
    matches!((state.binding_signature, signature), (Some(bound), Some(seen)) if bound != seen)
}

/// Replace the entry for the write's key or add one. A set the write found
/// stale is cleared and unbound first.
pub fn apply_set(target: &mut MaterialOverrides, write: MaterialOverrideWrite) {
    let state = &mut target.state;
    if is_stale(state, write.signature) {
        state.entries.clear();
        state.binding_signature = None;
    }
    match state.entries.iter_mut().find(|entry| entry.key == write.key) {
        Some(entry) => entry.value = write.value,
        None => state.entries.push(MaterialOverrideEntry {
            key: write.key,
            value: write.value,
        }),
    }
}

/// Remove the entry for `key`, if one is set.
pub fn apply_clear(target: &mut MaterialOverrides, key: MaterialPropertyKey) {
    target.state.entries.retain(|entry| entry.key != key);
}

/// Remove every entry and unbind the set, keeping its capacity.
pub fn apply_clear_all(target: &mut MaterialOverrides) {
    target.state.entries.clear();
    target.state.binding_signature = None;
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
    if is_stale(&current.state, property.signature) {
        return Ok(None);
    }
    match current.state.value(key) {
        Some(value) if value.kind() != kind => Err(MaterialOverrideError::PropertyKindMismatch { key }),
        value => Ok(value),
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
/// `bind_material_overrides` from changed sets and removals.
#[derive(Default)]
pub struct MaterialOverrideIndex {
    entities: Vec<Entity>,
    reader: ChangeReader,
    scratch: Vec<Entity>,
}

impl Resource for MaterialOverrideIndex {}

impl MaterialOverrideIndex {
    /// The entities with a non-empty set after the last bind, in entity order.
    pub fn entities(&self) -> &[Entity] {
        &self.entities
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
                    if let Some(removals) = world.get_resource_mut::<MaterialOverrideRemovals>() {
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

/// What the bind does to one set.
enum Bind {
    Keep,
    Clear,
    Judge(u64),
}

/// PreRender system, after the material stores sync and before draw lists
/// are collected: judge the writes held for a material that has now
/// loaded, clear a set whose material changed, and drop the set of an
/// entity left with no renderer. It visits the entities whose set changed
/// or whose renderer went, and those whose set is not empty.
pub fn bind_material_overrides(world: &mut World) {
    let Some(mut index) = world.remove_resource::<MaterialOverrideIndex>() else {
        return;
    };
    let read = world.change_read(&index.reader);
    let mut visit = std::mem::take(&mut index.scratch);
    visit.clear();
    visit.append(&mut index.entities);
    visit.extend(
        world
            .iter_component_changes_by_id(ComponentTypeId::of::<MaterialOverrides>(), read)
            .map(|change| change.entity),
    );
    if let Some(removals) = world.get_resource_mut::<MaterialOverrideRemovals>() {
        visit.append(&mut removals.entities);
    }
    visit.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    visit.dedup();

    let layouts = world.remove_resource::<MaterialBindingLayouts>();
    for &entity in &visit {
        if bind_entity(world, layouts.as_ref(), entity) {
            index.entities.push(entity);
        }
    }
    if let Some(layouts) = layouts {
        world.insert_resource(layouts);
    }
    index.reader.advance_to(world.change_read(&index.reader).through());
    index.scratch = visit;
    world.insert_resource(index);
}

/// Bind one entity's set; whether it is left non-empty.
fn bind_entity(world: &mut World, layouts: Option<&MaterialBindingLayouts>, entity: Entity) -> bool {
    if !world.is_alive(entity) {
        return false;
    }
    let material = match world_renderer_material(world, entity) {
        Ok(material) => Some(material),
        Err(MaterialOverrideError::MissingRenderer) => {
            world.remove_component::<MaterialOverrides>(entity);
            return false;
        }
        Err(_) => None,
    };
    let Some(overrides) = world.read_component::<MaterialOverrides>(entity) else {
        return false;
    };
    let state = &overrides.state;
    if state.entries.is_empty() {
        return false;
    }
    let layout = material.and_then(|material| layouts?.layout(material));
    let bind = match (layout, state.binding_signature) {
        (None, _) => Bind::Keep,
        (Some(layout), None) => Bind::Judge(layout.signature()),
        (Some(layout), Some(bound)) if bound == layout.signature() => Bind::Keep,
        (Some(_), Some(_)) => Bind::Clear,
    };
    match bind {
        Bind::Keep => true,
        Bind::Clear => {
            if let Some(overrides) = world.get_component_mut::<MaterialOverrides>(entity) {
                apply_clear_all(overrides);
            }
            false
        }
        Bind::Judge(signature) => {
            let Some(layout) = layout else {
                return true;
            };
            let Some(overrides) = world.get_component_mut::<MaterialOverrides>(entity) else {
                return false;
            };
            let state = &mut overrides.state;
            state
                .entries
                .retain(|entry| match check_layout_kind(layout, entry.key, entry.value.kind()) {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::warn!(?entity, %error, "dropped a material override its material does not take");
                        false
                    }
                });
            state.binding_signature = Some(signature);
            !state.entries.is_empty()
        }
    }
}
