use std::{collections::HashMap, sync::Arc};

use acacia_app::App;
use acacia_binary::{Table, Value};
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{Asset, AssetId, AssetRef, TextureKind, TextureRef};
use acacia_ecs::{Active, Component, Entity, IncludeInactive, Phase, Resource, World};
use acacia_gpu::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, TextureFormat};
use acacia_loader::{
    AssetError, AssetServer, Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentDescriptor, NodeError};

use crate::CameraViewportProviders;

/// System set in `LateUpdate` and `PreRender` that resolves newly assigned
/// `RenderTexture` camera targets before culling, UI layout, and drawing.
pub const PREPARE_CAMERA_TARGETS_SET: &str = "PrepareCameraTargets";

/// Why setting a camera's target texture failed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TargetTextureError {
    #[error("a camera target texture must be a render texture or render texture asset, not {0:?}")]
    UnsupportedKind(TextureKind),
    #[error("R32Float render textures cannot be used as a camera color target")]
    UnsupportedFormat,
}

/// The resolved drawing target of a camera's [`TextureRef`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraTargetTexture {
    /// Draw into the frame's output (window, game view or capture target).
    Frame,
    /// Draw into the registry render texture with these handle bits.
    RuntimeRenderTexture(u64),
    /// The camera names a render texture asset whose target is not ready yet,
    /// or an unsupported target; the camera draws nothing and must never fall
    /// back to the frame target.
    NotReady,
}

impl CameraTargetTexture {
    /// Whether the camera is ready to draw (either to the frame or to a render
    /// texture).
    pub const fn is_ready(self) -> bool {
        !matches!(self, Self::NotReady)
    }

    /// The registry handle bits when this camera draws into a render texture,
    /// or `None` for the frame target or an unready target.
    pub const fn handle_bits(self) -> Option<u64> {
        match self {
            Self::RuntimeRenderTexture(bits) => Some(bits),
            Self::Frame | Self::NotReady => None,
        }
    }
}

/// Validate that `texture` is an accepted camera target kind: empty (the frame
/// target), a render texture, or a render texture asset.
pub fn check_camera_target_texture(texture: TextureRef) -> Result<TextureRef, TargetTextureError> {
    match texture_ref_parts(texture) {
        TextureRefParts::Nil | TextureRefParts::RenderTexture(_) | TextureRefParts::RuntimeRenderTexture(_) => {
            Ok(texture)
        }
        TextureRefParts::Texture(_) => Err(TargetTextureError::UnsupportedKind(TextureKind::Texture)),
        TextureRefParts::RuntimeTexture(_) => Err(TargetTextureError::UnsupportedKind(TextureKind::RuntimeTexture)),
    }
}

/// Validate `texture` as a camera target kind and, when `world` holds
/// `RuntimeRenderTextureRegistry` and the texture's format is known, refuse
/// [`TextureFormat::R32Float`].
pub fn check_camera_target_texture_in_world(
    world: &World,
    texture: TextureRef,
) -> Result<TextureRef, TargetTextureError> {
    check_camera_target_texture(texture)?;
    if let TextureRefParts::RuntimeRenderTexture(bits) = texture_ref_parts(texture)
        && let Some(handle) = acacia_rhi::Handle::<RuntimeRenderTextureEntry>::from_bits(bits)
        && let Some(registry) = world.get_resource::<RuntimeRenderTextureRegistry>()
        && let Some(entry) = registry.get(handle)
        && entry.format == TextureFormat::R32Float
    {
        return Err(TargetTextureError::UnsupportedFormat);
    }
    Ok(texture)
}

/// An authored render texture: the size and color format of the one
/// registry render texture a camera draws into for this asset id. Scripts
/// name it through `AssetRef<RenderTexture>`; its fields stay with the
/// loader and the target resolution.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RenderTexture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    #[serde(default)]
    pub(crate) format: u8,
}

impl Resource for RenderTexture {}
impl Asset for RenderTexture {
    const TYPE_NAME: &'static str = "acacia.render.rendertexture";
}

/// An `AssetRef<RenderTexture>` names an authored render texture.
impl acacia_core::engine::TextureAssetType for RenderTexture {
    const KIND: TextureKind = TextureKind::RenderTexture;
}

pub struct RenderTextureAssetLoader;

impl AssetLoader for RenderTextureAssetLoader {
    type Asset = RenderTexture;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        let value =
            acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let asset: RenderTexture =
            acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        if asset.width == 0 || asset.height == 0 || !matches!(asset.format, 0 | 1) {
            return Err(AssetError::Deserialize(
                "render texture requires positive dimensions and a color format (0 or 1)".into(),
            ));
        }
        Ok(asset)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

pub struct RenderTextureAssetField;

impl DescriptorFieldGroup for RenderTextureAssetField {
    type Value = TextureRef;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            AssetRef::<RenderTexture>::descriptor_field_type()
        )]
    }

    fn encode_group(value: &TextureRef, field: &str, table: &mut Table) {
        let encoded = match texture_ref_parts(*value) {
            TextureRefParts::RenderTexture(id) => AssetRef::<RenderTexture>::new(id).encode_field(),
            _ => Value::String(String::new()),
        };
        table.insert(field.to_string(), encoded);
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<TextureRef, NodeError> {
        let reference = asset_reference(component, field, table)?;
        Ok(TextureRef::from(reference))
    }
}

fn asset_reference(component: &str, field: &str, table: &Table) -> Result<AssetRef<RenderTexture>, NodeError> {
    table
        .get(field)
        .map(|value| AssetRef::decode_field(component, field, value))
        .unwrap_or_else(|| Ok(AssetRef::nil()))
}

pub trait RenderTextureCamera: Component {
    fn target_texture(&self) -> TextureRef;
}

/// Start loading or resolving a deserialized camera's `RenderTexture`
/// target immediately so live editor edits see the registry target without
/// waiting for a frame tick.
pub fn with_render_texture_asset<C: RenderTextureCamera>(
    mut registration: NodeComponentDescriptor,
) -> NodeComponentDescriptor {
    let deserialize = registration.deserialize_fn;
    registration.deserialize_fn = Arc::new(move |world, entity, value| {
        deserialize(world, entity, value)?;
        prepare_target::<C>(world, entity);
        Ok(())
    });
    registration
}

struct AssetTarget {
    asset: Handle<RenderTexture>,
    target: Option<acacia_rhi::Handle<RuntimeRenderTextureEntry>>,
}

/// Resolved registry render textures backing loaded [`RenderTexture`]s.
#[derive(Default)]
pub struct AssetTargets(HashMap<AssetId, AssetTarget>);
impl Resource for AssetTargets {}

impl AssetTargets {
    pub(crate) fn handle_of(&self, id: AssetId) -> Option<acacia_rhi::Handle<RuntimeRenderTextureEntry>> {
        self.0.get(&id).and_then(|entry| entry.target)
    }
}

/// Resolve a camera's `target` reference against the world's [`AssetTargets`]
/// and [`RuntimeRenderTextureRegistry`].
pub fn resolve_camera_target(world: &World, target: TextureRef) -> CameraTargetTexture {
    resolve_camera_target_from(
        target,
        world.get_resource::<AssetTargets>().as_deref(),
        world.get_resource::<RuntimeRenderTextureRegistry>().as_deref(),
    )
}

/// Resolve a camera's `target` reference when the caller borrows
/// [`AssetTargets`] and [`RuntimeRenderTextureRegistry`] directly as system
/// parameters rather than `&World`.
pub fn resolve_camera_target_from(
    target: TextureRef,
    assets: Option<&AssetTargets>,
    registry: Option<&RuntimeRenderTextureRegistry>,
) -> CameraTargetTexture {
    match texture_ref_parts(target) {
        TextureRefParts::Nil => CameraTargetTexture::Frame,
        TextureRefParts::RuntimeRenderTexture(bits) => {
            if bits == 0 {
                return CameraTargetTexture::NotReady;
            }
            if let Some(registry) = registry
                && let Some(handle) = acacia_rhi::Handle::<RuntimeRenderTextureEntry>::from_bits(bits)
                && let Some(entry) = registry.get(handle)
                && entry.format == TextureFormat::R32Float
            {
                return CameraTargetTexture::NotReady;
            }
            CameraTargetTexture::RuntimeRenderTexture(bits)
        }
        TextureRefParts::RenderTexture(id) => {
            let Some(handle) = assets.and_then(|assets| assets.handle_of(id)) else {
                return CameraTargetTexture::NotReady;
            };
            if let Some(registry) = registry
                && registry.get(handle).is_none()
            {
                return CameraTargetTexture::NotReady;
            }
            CameraTargetTexture::RuntimeRenderTexture(handle.value())
        }
        TextureRefParts::Texture(_) | TextureRefParts::RuntimeTexture(_) => CameraTargetTexture::NotReady,
    }
}

pub fn register_render_texture_assets<C: RenderTextureCamera>(app: &mut App) {
    if app.world.get_resource::<AssetServer>().is_none() {
        app.add_resource(AssetServer::new());
    }
    app.world
        .resource_mut::<AssetServer>()
        .register_loader(RenderTextureAssetLoader);
    if app.world.get_resource::<RuntimeRenderTextureRegistry>().is_none() {
        app.add_resource(RuntimeRenderTextureRegistry::new());
    }
    if app.world.get_resource::<AssetTargets>().is_none() {
        app.add_resource(AssetTargets::default());
    }
    if app.world.get_resource::<CameraViewportProviders>().is_none() {
        app.add_resource(CameraViewportProviders::new());
    }
    app.world
        .resource_mut::<CameraViewportProviders>()
        .register_target_texture_provider(target_textures_into::<C>);
    app.schedule
        .add_exclusive_system(Phase::EarlyUpdate, prepare_targets::<C>);
    app.schedule
        .add_exclusive_system_to_set(Phase::LateUpdate, PREPARE_CAMERA_TARGETS_SET, prepare_targets::<C>);
    app.schedule
        .add_exclusive_system_to_set(Phase::PreRender, PREPARE_CAMERA_TARGETS_SET, prepare_targets::<C>);
}

/// Every active camera of type `C` that draws into a ready render texture.
fn target_textures_into<C: RenderTextureCamera>(world: &World, targets: &mut HashMap<Entity, u64>) {
    world.query_each::<(Entity, &C), Active, ()>(|(entity, camera)| {
        if let CameraTargetTexture::RuntimeRenderTexture(bits) = resolve_camera_target(world, camera.target_texture()) {
            targets.insert(entity, bits);
        }
    });
}

fn is_target_live(id: AssetId, assets: Option<&AssetTargets>, registry: Option<&RuntimeRenderTextureRegistry>) -> bool {
    let Some(handle) = assets.and_then(|assets| assets.handle_of(id)) else {
        return false;
    };
    registry.is_some_and(|registry| registry.get(handle).is_some())
}

fn prepare_targets<C: RenderTextureCamera>(world: &mut World) {
    let mut pending = Vec::new();
    {
        let assets = world.get_resource::<AssetTargets>();
        let registry = world.get_resource::<RuntimeRenderTextureRegistry>();
        world.query_each::<(Entity, &C), IncludeInactive, ()>(|(_, (_, camera))| {
            if let TextureRefParts::RenderTexture(id) = texture_ref_parts(camera.target_texture())
                && !is_target_live(id, assets.as_deref(), registry.as_deref())
            {
                pending.push(id);
            }
        });
    }
    if pending.is_empty() {
        return;
    }
    pending.sort_unstable_by_key(|id| id.value());
    pending.dedup();
    for id in pending {
        resolve_target(world, id);
    }
}

fn prepare_target<C: RenderTextureCamera>(world: &mut World, entity: Entity) {
    let Some(target) = world.get_component::<C>(entity).map(|camera| camera.target_texture()) else {
        return;
    };
    if let TextureRefParts::RenderTexture(id) = texture_ref_parts(target) {
        resolve_target(world, id);
    }
}

/// The handle bits of the registry render texture the render texture asset
/// `id` draws into, created on first use and kept in `AssetTargets`.
pub(crate) fn resolve_target(world: &mut World, id: AssetId) -> Option<u64> {
    if let Some(assets) = world.get_resource::<AssetTargets>()
        && let Some(entry) = assets.0.get(&id)
    {
        if let Some(target) = entry.target
            && world
                .get_resource::<RuntimeRenderTextureRegistry>()
                .is_some_and(|registry| registry.get(target).is_some())
        {
            return Some(target.value());
        }
        entry.asset.get()?;
    }
    let asset = world.get_resource::<AssetServer>()?.load::<RenderTexture>(id);
    let mut targets = world.remove_resource::<AssetTargets>().unwrap_or_default();
    let entry = targets.0.entry(id).or_insert(AssetTarget { asset, target: None });
    let result = (|| {
        let definition = entry.asset.get()?;
        let mut registry = world.get_resource_mut::<RuntimeRenderTextureRegistry>()?;
        let target = match entry.target {
            Some(target) if registry.get(target).is_some() => target,
            _ => {
                let target = registry.create(
                    definition.width,
                    definition.height,
                    acacia_gpu::engine::texture_format_from_u8(definition.format)?,
                )?;
                entry.target = Some(target);
                target
            }
        };
        Some(target.value())
    })();
    world.insert_resource(targets);
    result
}

#[cfg(test)]
#[path = "tests/render_texture_asset/mod.rs"]
mod tests;
