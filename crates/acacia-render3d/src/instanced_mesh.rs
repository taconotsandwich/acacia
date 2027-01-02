//! Instanced mesh rendering component: draws up to [`MAX_INSTANCED_MESH_INSTANCES`]
//! copies of one mesh and material from a single node through the shared
//! [`crate::StaticInstanceBatches`] and [`crate::InstanceTable`] pipeline.

use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_binary::Value;
use acacia_core::engine::{MeshRefParts, mesh_ref_from_parts, mesh_ref_parts};
use acacia_core::{AssetId, AssetRef, Matrix4x4, MeshRef, ShadowCastingMode};
use acacia_derive::Component;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_node::{DescriptorField, NodeComponentRegistry, NodeError};

use crate::components::MaterialId;
use crate::runtime_mesh::RuntimeMeshHandle;
use acacia_node::node_component::reject_legacy_casts_shadows;
use acacia_render::material::Material;

mod sync;

pub(crate) use sync::{install_instanced_mesh_sync, sync_instanced_mesh_renderers_system};

/// Maximum number of instances a single [`InstancedMeshRenderer`] accepts.
pub const MAX_INSTANCED_MESH_INSTANCES: usize = 1_000_000;

/// Coordinate space of the per-instance matrices on an [`InstancedMeshRenderer`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum InstanceSpace {
    /// Each instance matrix is relative to the owning node's world transform.
    #[default]
    Local = 0,
    /// Each instance matrix is already in world space; moving the owner node
    /// does not move instances.
    World = 1,
}

impl DescriptorField for InstanceSpace {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        acacia_api_desc::enum_field_type!(vec!["Local".into(), "World".into()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Local => "Local",
                Self::World => "World",
            }
            .into(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("Local") => Ok(Self::Local),
            Some("World") => Ok(Self::World),
            _ => Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be Local or World",
            )),
        }
    }
}

/// Why configuring or reading an [`InstancedMeshRenderer`] failed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InstancedMeshError {
    #[error("instance transform at index {index} contains a NaN or infinite component")]
    NonFiniteTransform { index: usize },
    #[error("instance index {index} is out of bounds for {count} instances")]
    IndexOutOfBounds { index: usize, count: usize },
    #[error("instance range {start}..+{len} is out of bounds for {count} instances")]
    RangeOutOfBounds { start: usize, len: usize, count: usize },
    #[error("visible count {visible} exceeds instance count {count}")]
    VisibleCountExceedsInstanceCount { visible: usize, count: usize },
    #[error("instance count {count} exceeds the limit of {limit}")]
    InstanceLimitExceeded { count: usize, limit: usize },
    #[error("instanced mesh renderer material must not be empty")]
    EmptyMaterial,
}

impl InstancedMeshError {
    /// Stable discriminant matching C# `InstancedMeshError` and
    /// `acacia_instanced_mesh_renderer_last_error`.
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::NonFiniteTransform { .. } => 0,
            Self::IndexOutOfBounds { .. } => 1,
            Self::RangeOutOfBounds { .. } => 2,
            Self::VisibleCountExceedsInstanceCount { .. } => 3,
            Self::InstanceLimitExceeded { .. } => 4,
            Self::EmptyMaterial => 5,
        }
    }
}

/// Draws up to [`MAX_INSTANCED_MESH_INSTANCES`] copies of one mesh and
/// material from a single node without creating an entity per copy.
///
/// Authored fields (`Mesh`, `Material`, `ShadowCastingMode`, `ReceiveShadows`,
/// `SortLayer`, `SortOrder`, `Space`) serialize in node files; runtime
/// instance transforms and `visible_count` are populated by scripts and never
/// serialized.
#[derive(Debug, Clone, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.render3d.InstancedMeshRenderer",
    icon = acacia_node::EditorIcons::CUBE,
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct InstancedMeshRenderer {
    #[node_component(rename = "Mesh")]
    pub(crate) mesh: Handle<Mesh>,
    #[node_component(rename = "Material")]
    pub(crate) material: MaterialId,
    #[node_component(rename = "ShadowCastingMode")]
    pub(crate) shadow_casting_mode: ShadowCastingMode,
    #[node_component(rename = "ReceiveShadows", default = true)]
    pub(crate) receive_shadows: bool,
    #[node_component(rename = "SortLayer")]
    pub(crate) sort_layer: SortLayer,
    #[node_component(rename = "SortOrder")]
    pub(crate) sort_order: SortOrder,
    #[node_component(rename = "Space")]
    pub(crate) space: InstanceSpace,
    /// Script-assigned runtime mesh handle, never authored or serialized.
    #[node_component(skip)]
    pub(crate) runtime_mesh: Option<RuntimeMeshHandle>,
    /// Per-instance transform matrices, populated at runtime by scripts.
    #[node_component(skip)]
    pub(crate) transforms: Vec<Matrix4x4>,
    /// Drawn prefix length (`0..=transforms.len()`).
    #[node_component(skip)]
    pub(crate) visible_count: usize,
}

impl Default for InstancedMeshRenderer {
    fn default() -> Self {
        Self {
            mesh: Handle::new(AssetId::NIL),
            material: MaterialId(AssetId::NIL),
            shadow_casting_mode: ShadowCastingMode::On,
            receive_shadows: true,
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            space: InstanceSpace::Local,
            runtime_mesh: None,
            transforms: Vec::new(),
            visible_count: 0,
        }
    }
}

/// Register the node descriptor and codecs for [`InstancedMeshRenderer`].
///
/// The decoder wrapper rejects legacy `CastsShadows` keys explicitly so older
/// authored scenes fail clearly instead of loading defaults silently.
pub fn register_instanced_mesh_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    let mut registration = InstancedMeshRenderer::node_component_registration();
    let decode = Arc::clone(&registration.deserialize_fn);
    registration.deserialize_fn = Arc::new(move |world, entity, value| {
        reject_legacy_casts_shadows("InstancedMeshRenderer", value)?;
        decode(world, entity, value)
    });
    registry.register_custom(registration);
}

impl InstancedMeshRenderer {
    /// The mesh drawn for every instance: an imported mesh asset, a
    /// [`crate::RuntimeMesh`], or [`MeshRef::nil()`].
    pub fn mesh(&self) -> MeshRef {
        if let Some(handle) = self.runtime_mesh {
            return mesh_ref_from_parts(MeshRefParts::Runtime(handle.value()));
        }
        let id = self.mesh.id();
        if id == AssetId::NIL {
            MeshRef::nil()
        } else {
            mesh_ref_from_parts(MeshRefParts::Asset(id))
        }
    }

    /// Assign the mesh drawn for every instance.
    pub fn set_mesh(&mut self, mesh: MeshRef) {
        apply_set_mesh(self, mesh);
    }

    /// Builder setting [`Self::mesh`].
    #[must_use]
    pub fn with_mesh(mut self, mesh: MeshRef) -> Self {
        self.set_mesh(mesh);
        self
    }

    /// The material drawn for every instance.
    pub fn material(&self) -> AssetRef<Material> {
        self.material.into()
    }

    /// Assign the material drawn for every instance. Rejects a nil material id.
    pub fn set_material(&mut self, material: AssetRef<Material>) -> Result<(), InstancedMeshError> {
        let validated = check_set_material(material.into())?;
        apply_set_material(self, validated);
        Ok(())
    }

    /// Builder setting [`Self::material`]. Rejects a nil material id.
    pub fn with_material(mut self, material: AssetRef<Material>) -> Result<Self, InstancedMeshError> {
        self.set_material(material)?;
        Ok(self)
    }

    /// How this batch participates in shadow-map and scene passes.
    pub const fn shadow_casting_mode(&self) -> ShadowCastingMode {
        self.shadow_casting_mode
    }

    /// Set how this batch participates in shadow-map and scene passes.
    pub fn set_shadow_casting_mode(&mut self, shadow_casting_mode: ShadowCastingMode) {
        self.shadow_casting_mode = shadow_casting_mode;
    }

    /// Builder setting [`Self::shadow_casting_mode`].
    #[must_use]
    pub const fn with_shadow_casting_mode(mut self, shadow_casting_mode: ShadowCastingMode) -> Self {
        self.shadow_casting_mode = shadow_casting_mode;
        self
    }

    /// Whether this batch receives direct shadow maps and screen-space contact
    /// shadows. Cloud shadows, baked lightmaps, probes, and ambient light are
    /// unaffected.
    pub const fn receive_shadows(&self) -> bool {
        self.receive_shadows
    }

    /// Set whether this batch receives direct shadow maps and screen-space
    /// contact shadows. Cloud shadows, baked lightmaps, probes, and ambient
    /// light are unaffected.
    pub fn set_receive_shadows(&mut self, receive_shadows: bool) {
        self.receive_shadows = receive_shadows;
    }

    /// Builder setting [`Self::receive_shadows`].
    #[must_use]
    pub const fn with_receive_shadows(mut self, receive_shadows: bool) -> Self {
        self.receive_shadows = receive_shadows;
        self
    }

    /// Sort layer index (lower draws first).
    pub const fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    /// Set the sort layer.
    pub fn set_sort_layer(&mut self, sort_layer: SortLayer) {
        self.sort_layer = sort_layer;
    }

    /// Builder setting [`Self::sort_layer`].
    #[must_use]
    pub const fn with_sort_layer(mut self, sort_layer: SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    /// Sort order within [`Self::sort_layer`] (lower draws first).
    pub const fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    /// Set the sort order.
    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        self.sort_order = sort_order;
    }

    /// Builder setting [`Self::sort_order`].
    #[must_use]
    pub const fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }

    /// Coordinate space of the stored per-instance transforms.
    pub const fn space(&self) -> InstanceSpace {
        self.space
    }

    /// Set the coordinate space of the per-instance transforms.
    pub fn set_space(&mut self, space: InstanceSpace) {
        self.space = space;
    }

    /// Builder setting [`Self::space`].
    #[must_use]
    pub const fn with_space(mut self, space: InstanceSpace) -> Self {
        self.space = space;
        self
    }

    /// Total allocated instance slots on this renderer.
    pub fn instance_count(&self) -> usize {
        self.transforms.len()
    }

    /// Number of leading instances (`0..=instance_count`) currently drawn.
    pub const fn visible_count(&self) -> usize {
        self.visible_count
    }

    /// Set how many leading instances (`0..=instance_count`) draw without
    /// reallocating instance storage.
    pub fn set_visible_count(&mut self, count: usize) -> Result<(), InstancedMeshError> {
        let validated = check_set_visible_count(self.transforms.len(), count)?;
        apply_set_visible_count(self, validated);
        Ok(())
    }

    /// Replace all instance transforms and reset [`Self::visible_count`] to
    /// `transforms.len()`.
    ///
    /// Accepts up to [`MAX_INSTANCED_MESH_INSTANCES`] transforms, though a GPU
    /// device with a smaller storage buffer binding limit may hold fewer; a
    /// batch that exceeds the device limit is skipped with an error log while
    /// the rest of the scene continues drawing.
    pub fn set_transforms(&mut self, transforms: &[Matrix4x4]) -> Result<(), InstancedMeshError> {
        check_set_transforms(transforms)?;
        apply_set_transforms(self, transforms.to_vec());
        Ok(())
    }

    /// Overwrite a contiguous slice of instance transforms starting at `start`
    /// without changing [`Self::instance_count`] or [`Self::visible_count`].
    pub fn set_transforms_range(&mut self, start: usize, transforms: &[Matrix4x4]) -> Result<(), InstancedMeshError> {
        check_set_transforms_range(self.transforms.len(), start, transforms)?;
        apply_set_transforms_range(self, start, transforms);
        Ok(())
    }

    /// Overwrite one instance transform at `index`.
    pub fn set_transform(&mut self, index: usize, transform: Matrix4x4) -> Result<(), InstancedMeshError> {
        let validated = check_set_transform(self.transforms.len(), index, transform)?;
        apply_set_transform(self, index, validated);
        Ok(())
    }

    /// Read the stored instance transform at `index`.
    pub fn get_transform(&self, index: usize) -> Result<Matrix4x4, InstancedMeshError> {
        let count = self.transforms.len();
        self.transforms
            .get(index)
            .copied()
            .ok_or(InstancedMeshError::IndexOutOfBounds { index, count })
    }

    /// Remove all instances and reset [`Self::visible_count`] to `0`.
    pub fn clear(&mut self) {
        apply_clear(self);
    }

    pub(crate) fn set_asset_handle(&mut self, mesh: Handle<Mesh>) {
        self.mesh = mesh;
        self.runtime_mesh = None;
    }
}

/// Pure validation for [`InstancedMeshRenderer::set_material`].
pub(crate) fn check_set_material(material: MaterialId) -> Result<MaterialId, InstancedMeshError> {
    if material.0 == AssetId::NIL {
        return Err(InstancedMeshError::EmptyMaterial);
    }
    Ok(material)
}

/// Infallible apply for [`InstancedMeshRenderer::set_material`].
pub(crate) fn apply_set_material(target: &mut InstancedMeshRenderer, material: MaterialId) {
    target.material = material;
}

/// Infallible apply for [`InstancedMeshRenderer::set_mesh`].
pub(crate) fn apply_set_mesh(target: &mut InstancedMeshRenderer, mesh: MeshRef) {
    match mesh_ref_parts(mesh) {
        MeshRefParts::Nil => {
            target.mesh = Handle::new(AssetId::NIL);
            target.runtime_mesh = None;
        }
        MeshRefParts::Asset(id) => {
            if target.runtime_mesh.is_some() || target.mesh.id() != id {
                target.mesh = Handle::new(id);
                target.runtime_mesh = None;
            }
        }
        MeshRefParts::Runtime(bits) => {
            target.mesh = Handle::new(AssetId::NIL);
            target.runtime_mesh = RuntimeMeshHandle::from_bits(bits);
        }
    }
}

/// Pure validation for [`InstancedMeshRenderer::set_visible_count`].
pub(crate) fn check_set_visible_count(count: usize, visible: usize) -> Result<usize, InstancedMeshError> {
    if visible > count {
        return Err(InstancedMeshError::VisibleCountExceedsInstanceCount { visible, count });
    }
    Ok(visible)
}

/// Infallible apply for [`InstancedMeshRenderer::set_visible_count`].
pub(crate) fn apply_set_visible_count(target: &mut InstancedMeshRenderer, visible: usize) {
    target.visible_count = visible;
}

/// Pure validation for [`InstancedMeshRenderer::set_transforms`].
pub(crate) fn check_set_transforms(transforms: &[Matrix4x4]) -> Result<(), InstancedMeshError> {
    if transforms.len() > MAX_INSTANCED_MESH_INSTANCES {
        return Err(InstancedMeshError::InstanceLimitExceeded {
            count: transforms.len(),
            limit: MAX_INSTANCED_MESH_INSTANCES,
        });
    }
    for (index, matrix) in transforms.iter().enumerate() {
        if !matrix.is_finite() {
            return Err(InstancedMeshError::NonFiniteTransform { index });
        }
    }
    Ok(())
}

/// Infallible apply for [`InstancedMeshRenderer::set_transforms`].
pub(crate) fn apply_set_transforms(target: &mut InstancedMeshRenderer, transforms: Vec<Matrix4x4>) {
    target.visible_count = transforms.len();
    target.transforms = transforms;
}

/// Pure validation for [`InstancedMeshRenderer::set_transforms_range`].
pub(crate) fn check_set_transforms_range(
    count: usize,
    start: usize,
    transforms: &[Matrix4x4],
) -> Result<(), InstancedMeshError> {
    let end = start.checked_add(transforms.len());
    if end.is_none_or(|end| end > count) {
        return Err(InstancedMeshError::RangeOutOfBounds {
            start,
            len: transforms.len(),
            count,
        });
    }
    for (offset, matrix) in transforms.iter().enumerate() {
        if !matrix.is_finite() {
            return Err(InstancedMeshError::NonFiniteTransform { index: start + offset });
        }
    }
    Ok(())
}

/// Infallible apply for [`InstancedMeshRenderer::set_transforms_range`].
pub(crate) fn apply_set_transforms_range(target: &mut InstancedMeshRenderer, start: usize, transforms: &[Matrix4x4]) {
    if let Some(slot) = target.transforms.get_mut(start..start + transforms.len()) {
        slot.copy_from_slice(transforms);
    }
}

/// Pure validation for [`InstancedMeshRenderer::set_transform`].
pub(crate) fn check_set_transform(
    count: usize,
    index: usize,
    transform: Matrix4x4,
) -> Result<Matrix4x4, InstancedMeshError> {
    if index >= count {
        return Err(InstancedMeshError::IndexOutOfBounds { index, count });
    }
    if !transform.is_finite() {
        return Err(InstancedMeshError::NonFiniteTransform { index });
    }
    Ok(transform)
}

/// Infallible apply for [`InstancedMeshRenderer::set_transform`].
pub(crate) fn apply_set_transform(target: &mut InstancedMeshRenderer, index: usize, transform: Matrix4x4) {
    if let Some(slot) = target.transforms.get_mut(index) {
        *slot = transform;
    }
}

/// Infallible apply for [`InstancedMeshRenderer::clear`].
pub(crate) fn apply_clear(target: &mut InstancedMeshRenderer) {
    target.transforms.clear();
    target.visible_count = 0;
}

/// Engine-facing validated header snapshot of an [`InstancedMeshRenderer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstancedMeshHeader {
    pub mesh: MeshRef,
    pub material: MaterialId,
    pub shadow_casting_mode: ShadowCastingMode,
    pub receive_shadows: bool,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub space: InstanceSpace,
}

impl InstancedMeshHeader {
    /// Snapshot the authored fields of `renderer`.
    pub fn from_renderer(renderer: &InstancedMeshRenderer) -> Self {
        Self {
            mesh: renderer.mesh(),
            material: renderer.material().into(),
            shadow_casting_mode: renderer.shadow_casting_mode(),
            receive_shadows: renderer.receive_shadows(),
            sort_layer: renderer.sort_layer(),
            sort_order: renderer.sort_order(),
            space: renderer.space(),
        }
    }
}

/// Pure validation for writing authored header fields on an
/// [`InstancedMeshRenderer`]. Rejects clearing a previously non-empty material
/// back to nil with [`InstancedMeshError::EmptyMaterial`].
pub(crate) fn check_set_header(
    current: InstancedMeshHeader,
    next: InstancedMeshHeader,
) -> Result<InstancedMeshHeader, InstancedMeshError> {
    if next.material.0 == AssetId::NIL && current.material.0 != AssetId::NIL {
        return Err(InstancedMeshError::EmptyMaterial);
    }
    Ok(next)
}

/// Infallible apply for writing validated header fields onto `target`.
pub(crate) fn apply_set_header(target: &mut InstancedMeshRenderer, header: InstancedMeshHeader) {
    apply_set_mesh(target, header.mesh);
    target.material = header.material;
    target.shadow_casting_mode = header.shadow_casting_mode;
    target.receive_shadows = header.receive_shadows;
    target.sort_layer = header.sort_layer;
    target.sort_order = header.sort_order;
    target.space = header.space;
}

#[cfg(test)]
#[path = "tests/instanced_mesh/mod.rs"]
mod tests;
