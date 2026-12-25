use std::{collections::HashMap, marker::PhantomData, sync::Arc};

use acacia_app::App;
use acacia_binary::{Table, Value};
use acacia_core::{Asset, AssetId, AssetRef, TextureKind};
use acacia_ecs::{Active, Component, ComponentClone, Entity, IncludeInactive, Phase, Resource, World};
use acacia_gpu::{RenderTextureEntry, RenderTextureRegistry};
use acacia_loader::{
    AssetError, AssetServer, Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentDescriptor, NodeError};

use crate::CameraViewportProviders;

/// An authored render texture: the size and color format of the one
/// registry render texture a camera draws into for this asset id. Scripts
/// name it through `AssetRef<RenderTextureAsset>`; its fields stay with the
/// loader and the target resolution.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RenderTextureAsset {
    pub(crate) width: u32,
    pub(crate) height: u32,
    #[serde(default)]
    pub(crate) format: u8,
}

impl Resource for RenderTextureAsset {}
impl Asset for RenderTextureAsset {
    const TYPE_NAME: &'static str = "RenderTextureAsset";
}

/// An `AssetRef<RenderTextureAsset>` names an authored render texture.
impl acacia_core::engine::TextureAssetType for RenderTextureAsset {
    const KIND: TextureKind = TextureKind::RenderAsset;
}

pub struct RenderTextureAssetLoader;

impl AssetLoader for RenderTextureAssetLoader {
    type Asset = RenderTextureAsset;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        let value =
            acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let asset: RenderTextureAsset =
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
    type Value = u64;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            AssetRef::<RenderTextureAsset>::descriptor_field_type()
        )]
    }

    fn encode_group(_: &u64, field: &str, table: &mut Table) {
        table.insert(field.to_string(), Value::String(String::new()));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<u64, NodeError> {
        asset_reference(component, field, table)?;
        Ok(0)
    }
}

fn asset_reference(component: &str, field: &str, table: &Table) -> Result<AssetRef<RenderTextureAsset>, NodeError> {
    table
        .get(field)
        .map(|value| AssetRef::decode_field(component, field, value))
        .unwrap_or_else(|| Ok(AssetRef::nil()))
}

pub trait RenderTextureCamera: Component {
    fn target_texture(&self) -> u64;
    fn set_target_texture(&mut self, handle: u64);
}

pub fn render_texture_ready<C: RenderTextureCamera>(world: &World, entity: Entity) -> bool {
    world
        .get_component::<TargetBinding<C>>(entity)
        .is_none_or(|binding| binding.reference.is_nil() || binding.last_handle != 0)
}

struct TargetBinding<C: Component> {
    reference: AssetRef<RenderTextureAsset>,
    last_handle: u64,
    camera: PhantomData<fn() -> C>,
}

/// A copied camera keeps its target texture, so its binding is copied with
/// it.
impl<C: Component> Clone for TargetBinding<C> {
    fn clone(&self) -> Self {
        Self {
            reference: self.reference,
            last_handle: self.last_handle,
            camera: PhantomData,
        }
    }
}

impl<C: Component> Component for TargetBinding<C> {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        core::any::type_name::<Self>()
    }
}

pub fn with_render_texture_asset<C: RenderTextureCamera>(
    mut registration: NodeComponentDescriptor,
    field: &'static str,
) -> NodeComponentDescriptor {
    let deserialize = registration.deserialize_fn;
    let component = registration.name;
    registration.deserialize_fn = Arc::new(move |world, entity, value| {
        let table = acacia_node::node_component::expect_table(value, component)?;
        let reference = asset_reference(component, field, table)?;
        deserialize(world, entity, value)?;
        world.register_component::<TargetBinding<C>>(TargetBinding::<C>::name());
        world.add_component(
            entity,
            TargetBinding::<C> {
                reference,
                last_handle: 0,
                camera: PhantomData,
            },
        );
        prepare_target::<C>(world, entity);
        Ok(())
    });
    #[cfg(any(feature = "authoring", test))]
    if let Some(serialize) = registration.serialize_fn {
        registration.serialize_fn = Some(Arc::new(move |world, entity| {
            let Some(mut value) = serialize(world, entity)? else {
                return Ok(None);
            };
            if let (Some(binding), Some(camera), Some(table)) = (
                world.get_component::<TargetBinding<C>>(entity),
                world.get_component::<C>(entity),
                value.as_table_mut(),
            ) && camera.target_texture() == binding.last_handle
            {
                table.insert(field.to_string(), binding.reference.encode_field());
            }
            Ok(Some(value))
        }));
    }
    registration
}

struct AssetTarget {
    asset: Handle<RenderTextureAsset>,
    target: Option<acacia_rhi::Handle<RenderTextureEntry>>,
}

#[derive(Default)]
struct AssetTargets(HashMap<AssetId, AssetTarget>);
impl Resource for AssetTargets {}

pub fn register_render_texture_assets<C: RenderTextureCamera>(app: &mut App) {
    if app.world.get_resource::<AssetServer>().is_none() {
        app.add_resource(AssetServer::new());
    }
    app.world
        .resource_mut::<AssetServer>()
        .register_loader(RenderTextureAssetLoader);
    if app.world.get_resource::<RenderTextureRegistry>().is_none() {
        app.add_resource(RenderTextureRegistry::new());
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
}

/// Every active camera of type `C` that draws into a render texture.
fn target_textures_into<C: RenderTextureCamera>(world: &World, targets: &mut HashMap<Entity, u64>) {
    world.query_each::<(Entity, &C), Active, ()>(|(entity, camera)| {
        let target = camera.target_texture();
        if target != 0 {
            targets.insert(entity, target);
        }
    });
}

fn prepare_targets<C: RenderTextureCamera>(world: &mut World) {
    let mut entities = Vec::new();
    world.query_each::<(Entity, &C, &TargetBinding<C>), IncludeInactive, ()>(|(_, (entity, _, _))| {
        entities.push(entity)
    });
    for entity in entities {
        prepare_target::<C>(world, entity);
    }
}

fn prepare_target<C: RenderTextureCamera>(world: &mut World, entity: Entity) {
    let Some((reference, last_handle, current)) = world.get_component::<TargetBinding<C>>(entity).and_then(|binding| {
        world
            .get_component::<C>(entity)
            .map(|camera| (binding.reference, binding.last_handle, camera.target_texture()))
    }) else {
        return;
    };
    if reference.is_nil() {
        return;
    }
    if current != last_handle {
        if let Some(mut binding) = world.get_component_mut::<TargetBinding<C>>(entity) {
            binding.reference = AssetRef::nil();
        }
        return;
    }
    let Some(handle) = resolve_target(world, reference.id()) else {
        return;
    };
    if let Some(mut camera) = world.get_component_mut::<C>(entity) {
        camera.set_target_texture(handle);
    }
    if let Some(mut binding) = world.get_component_mut::<TargetBinding<C>>(entity) {
        binding.last_handle = handle;
    }
}

/// The handle bits of the registry render texture the render texture asset
/// `id` draws into, created on first use and kept in `AssetTargets`.
pub(crate) fn resolve_target(world: &mut World, id: AssetId) -> Option<u64> {
    let asset = world.get_resource::<AssetServer>()?.load::<RenderTextureAsset>(id);
    let mut targets = world.remove_resource::<AssetTargets>().unwrap_or_default();
    let entry = targets.0.entry(id).or_insert(AssetTarget { asset, target: None });
    let result = (|| {
        let definition = entry.asset.get()?;
        let mut registry = world.get_resource_mut::<RenderTextureRegistry>()?;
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
