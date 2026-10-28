use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, World};
use acacia_gpu::{
    api::{Texture, TextureView},
    GpuDevice, GpuError, TextureHandle, TextureStore,
};
use acacia_render::CurrentRenderZones;
use acacia_shader::ShaderError;

use super::{CloudRender, GpuClouds};
use crate::cloud_noise_upload::CloudNoiseState;
use crate::VolumetricClouds;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CloudKey {
    pub params: GpuClouds,
    pub weather: TextureHandle,
}

#[derive(Clone)]
pub(crate) struct CloudField {
    pub(super) physical: GpuClouds,
    pub(super) wind: glam::Vec2,
    pub key: CloudKey,
    pub noise: Arc<[Texture; 2]>,
    pub weather: TextureView,
    pub cast_shadows: bool,
}

/// Scene outputs retain their explicit query, including no query for a retained
/// upload. Only the environment cubemap is sampled at origin/full layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CloudQuery {
    View(Option<CurrentRenderZones>),
    EnvironmentOrigin,
}

pub(crate) fn selected_clouds(world: &World) -> Option<(Entity, VolumetricClouds)> {
    let mut selected: Option<(Entity, VolumetricClouds)> = None;
    world.query_each::<(Entity, &VolumetricClouds), Active, ()>(|(entity, clouds)| {
        if clouds.validate().is_ok() && selected.as_ref().is_none_or(|(lowest, _)| entity < *lowest)
        {
            selected = Some((entity, clouds.clone()));
        }
    });
    selected
}

pub(crate) fn clouds_for_query(world: &World, query: CloudQuery) -> Option<VolumetricClouds> {
    let (_, clouds) = selected_clouds(world)?;
    let clouds = match query {
        CloudQuery::View(zones) => crate::cloud_zone::for_query(world, &clouds, zones.as_ref()),
        CloudQuery::EnvironmentOrigin => {
            crate::cloud_zone::at_point(world, &clouds, glam::Vec3::ZERO, u32::MAX)
        }
    };
    (clouds.coverage > 0.0 && clouds.extinction > 0.0).then_some(clouds)
}

pub(super) fn prepare_field(
    world: &mut World,
    state: &mut CloudRender,
    query: CloudQuery,
    pre_exposure: f32,
) -> Result<Option<CloudField>, ShaderError> {
    let Some(clouds) = clouds_for_query(world, query) else {
        return Ok(None);
    };
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return Ok(None);
    };
    if state.device != Some(gpu.id()) {
        *state = CloudRender {
            device: Some(gpu.id()),
            ..Default::default()
        };
    }
    let mut noise = world
        .remove_resource::<CloudNoiseState>()
        .ok_or_else(|| GpuError::Command("cloud noise owner is unavailable".into()))?;
    let result = noise.ensure(&gpu);
    let textures = noise.textures.clone();
    world.insert_resource(noise);
    result?;
    let noise =
        textures.ok_or_else(|| GpuError::Command("cloud noise was not initialized".into()))?;
    let atmosphere = crate::atmosphere_luts::scene_atmosphere(world).and_then(|base| match query {
        CloudQuery::View(zones) => crate::atmosphere_zone::for_query(world, &base, zones.as_ref()),
        CloudQuery::EnvironmentOrigin => {
            crate::atmosphere_zone::at_point(world, &base, glam::Vec3::ZERO, u32::MAX)
        }
    });
    let params = GpuClouds::for_scene(world, &clouds, atmosphere.as_ref(), pre_exposure);
    let mut store = world
        .remove_resource::<TextureStore>()
        .ok_or_else(|| GpuError::Command("cloud texture owner is unavailable".into()))?;
    let weather = state
        .weather
        .resolve(world, &gpu, &mut store, clouds.weather_map);
    world.insert_resource(store);
    // A requested asset still loading has no resolved rendered cloud field yet.
    let Some((handle, weather)) = weather else {
        return Ok(None);
    };
    Ok(Some(CloudField {
        physical: GpuClouds::for_scene(world, &clouds, atmosphere.as_ref(), 1.0),
        wind: clouds.wind,
        key: CloudKey {
            params,
            weather: handle,
        },
        noise,
        weather,
        cast_shadows: clouds.cast_shadows,
    }))
}

pub(crate) fn field_for_query(
    world: &mut World,
    query: CloudQuery,
    pre_exposure: f32,
) -> Result<Option<CloudField>, ShaderError> {
    let Some(mut state) = world.remove_resource::<CloudRender>() else {
        return Ok(None);
    };
    let result = prepare_field(world, &mut state, query, pre_exposure);
    world.insert_resource(state);
    result
}
