use acacia_core::engine::ToGlam;
use std::collections::HashSet;
use std::sync::Arc;

use acacia_app::SortLayer;
use acacia_core::{Asset, AssetId};
use acacia_ecs::{World, WorldTransform2D};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::{SpriteAlphaEncoding, SpriteRenderResources, TextureAtlas};
use glam::{Mat4, Quat};

use super::render::ShapeRenderFrame;
use super::render_resources::{GpuPart, GpuShape, ShapeRenderResources};
use super::{ShapeMeshCache, ShapeVertex, Terrain2D};

pub(super) fn prepare_gpu_shapes(world: &mut World) {
    let Some(view_layout) = world
        .get_resource::<SpriteRenderResources>()
        .map(|resources| resources.view_bgl.clone())
    else {
        return;
    };
    let Some(gpu) = world.remove_resource::<GpuDevice>() else {
        return;
    };
    let Some(mut textures) = world.remove_resource::<TextureStore>() else {
        world.insert_resource(gpu);
        return;
    };
    let previous = world.remove_resource::<ShapeRenderResources>();
    let result = match previous {
        Some(resources) if resources.view_layout == view_layout => Ok(resources),
        previous => {
            if let Some(resources) = previous {
                resources.release_textures(&mut textures);
            }
            ShapeRenderResources::new(&gpu, &mut textures, view_layout)
        }
    };
    match result {
        Ok(mut resources) => {
            let entities: Vec<_> = world
                .get_resource::<ShapeRenderFrame>()
                .map(|frame| frame.draws.iter().map(|(entity, _)| *entity).collect())
                .unwrap_or_default();
            resources.shapes.retain(|entity, _| {
                world.is_alive(*entity)
                    && world.get_component::<Terrain2D>(*entity).is_some()
                    && world.get_component::<ShapeMeshCache>(*entity).is_some()
            });
            for entity in entities {
                let Some(terrain) = world.get_component::<Terrain2D>(entity) else {
                    continue;
                };
                let Some(cache) = world.get_component::<ShapeMeshCache>(entity) else {
                    continue;
                };
                let transform = world
                    .get_component::<WorldTransform2D>(entity)
                    .map(|transform| *transform)
                    .unwrap_or_default();
                let server = world.get_resource::<AssetServer>();
                let sort_layer = acacia_render2d::engine::effective_sort_layer(world, entity, terrain.sort_layer);
                if let Err(error) = upload_shape(
                    &gpu,
                    &mut textures,
                    &mut resources,
                    server.as_deref(),
                    entity,
                    &terrain,
                    &cache,
                    transform,
                    sort_layer,
                ) {
                    resources.shapes.remove(&entity);
                    tracing::warn!(%error, "failed to upload Terrain2D mesh");
                }
            }
            let used: HashSet<_> = resources
                .shapes
                .values()
                .flat_map(|shape| &shape.parts)
                .flat_map(|part| [part.color_handle, part.normal_handle])
                .flatten()
                .collect();
            resources.images.retain(|_, (_, handle)| {
                if used.contains(handle) {
                    true
                } else {
                    let _ = textures.release(*handle);
                    false
                }
            });
            world.insert_resource(resources);
        }
        Err(error) => tracing::warn!(%error, "failed to initialize Terrain2D resources"),
    }
    world.insert_resource(textures);
    world.insert_resource(gpu);
}

struct Part<'a> {
    vertices: &'a [ShapeVertex],
    indices: &'a [u32],
    color: AssetId,
    normal: Option<AssetId>,
    fill: bool,
}

fn parts(cache: &ShapeMeshCache) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    if let Some(profile) = cache.profile.as_ref()
        && let Some(color) = profile.fill.texture.filter(|_| !cache.mesh.fill_indices.is_empty())
    {
        parts.push(Part {
            vertices: &cache.mesh.fill_vertices,
            indices: &cache.mesh.fill_indices,
            color,
            normal: profile.fill.normal_map,
            fill: true,
        });
    }
    parts.extend(
        cache
            .mesh
            .edge_batches
            .iter()
            .filter(|batch| !batch.indices.is_empty())
            .map(|batch| Part {
                vertices: &batch.vertices,
                indices: &batch.indices,
                color: batch.atlas,
                normal: batch.normal_map,
                fill: false,
            }),
    );
    parts
}

#[allow(clippy::too_many_arguments)]
fn upload_shape(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    resources: &mut ShapeRenderResources,
    server: Option<&AssetServer>,
    entity: acacia_core::Entity,
    terrain: &Terrain2D,
    cache: &ShapeMeshCache,
    transform: WorldTransform2D,
    sort_layer: SortLayer,
) -> Result<(), GpuError> {
    let parts = parts(cache);
    let mut shape = match resources.shapes.remove(&entity) {
        Some(shape) if shape.revision == cache.revision => shape,
        _ => GpuShape {
            revision: cache.revision,
            parts: parts
                .iter()
                .map(|part| GpuPart::new(gpu, resources, part.vertices, part.indices))
                .collect::<Result<_, _>>()?,
        },
    };
    for (part, uploaded) in parts.iter().zip(&mut shape.parts) {
        let (color, premultiplied) = if part.fill {
            (
                image_texture(gpu, textures, resources, server, part.color, false),
                false,
            )
        } else {
            atlas_texture(gpu, textures, resources, server, cache, part.color)
        };
        let normal = part.normal.map_or(Some(resources.neutral), |id| {
            let handle = cache
                .sprites
                .values()
                .filter_map(|sprite| acacia_render2d::engine::sprite_normal_map(sprite))
                .find(|handle| handle.id() == id)
                .cloned()
                .unwrap_or_else(|| Handle::new(id));
            image_handle_texture(gpu, textures, resources, server, &handle, true)
        });
        if uploaded.color_handle != color {
            uploaded.color = color
                .map(|handle| resources.texture_binding(gpu, textures, handle, part.fill))
                .transpose()?;
            uploaded.color_handle = color;
        }
        if uploaded.normal_handle != normal {
            uploaded.normal = normal
                .map(|handle| resources.texture_binding(gpu, textures, handle, part.fill))
                .transpose()?;
            uploaded.normal_handle = normal;
        }
        let matrix = Mat4::from_scale_rotation_translation(
            transform.scale().to_glam().extend(1.0),
            Quat::from_rotation_z(transform.rotation()),
            transform.position().to_glam().extend(0.0),
        );
        let mut uniform = matrix.to_cols_array().to_vec();
        uniform.extend([
            terrain.color.r(),
            terrain.color.g(),
            terrain.color.b(),
            terrain.color.a(),
        ]);
        uniform.extend([
            terrain.fill_pixels_per_unit,
            u8::from(terrain.world_space_uv) as f32,
            u8::from(part.fill) as f32,
            0.0,
        ]);
        uniform.extend([u8::from(premultiplied) as f32, f32::from(sort_layer.index()), 0.0, 0.0]);
        let bytes: &[u8] = bytemuck::cast_slice(&uniform);
        if uploaded.uniform_bytes != bytes {
            gpu.write_buffer(&uploaded.uniform, 0, bytes)?;
            uploaded.uniform_bytes = bytes.to_vec();
        }
    }
    resources.shapes.insert(entity, shape);
    Ok(())
}

fn canonical<T: Asset>(server: Option<&AssetServer>, handle: &Handle<T>) -> Handle<T> {
    if handle.get().is_some() {
        return handle.clone();
    }
    server.map_or_else(
        || handle.clone(),
        |server| {
            server
                .get_handle(handle.id())
                .unwrap_or_else(|| server.load(handle.id()))
        },
    )
}

fn image_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    resources: &mut ShapeRenderResources,
    server: Option<&AssetServer>,
    id: AssetId,
    normal: bool,
) -> Option<GpuTextureId> {
    image_handle_texture(gpu, textures, resources, server, &Handle::new(id), normal)
}

fn image_handle_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    resources: &mut ShapeRenderResources,
    server: Option<&AssetServer>,
    handle: &Handle<Texture>,
    normal: bool,
) -> Option<GpuTextureId> {
    let id = handle.id();
    let image = canonical(server, handle).get()?;
    if let Some((previous, handle)) = resources.images.get(&(id, normal))
        && Arc::ptr_eq(previous, &image)
    {
        return Some(*handle);
    }
    let handle = if normal {
        acacia_render2d::atlas_upload::upload_normal_image(gpu, textures, &image)
    } else {
        acacia_render2d::atlas_upload::upload_image(gpu, textures, &image)
    }?;
    if let Some((_, previous)) = resources.images.insert((id, normal), (image, handle)) {
        let _ = textures.release(previous);
    }
    Some(handle)
}

fn atlas_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    resources: &mut ShapeRenderResources,
    server: Option<&AssetServer>,
    cache: &ShapeMeshCache,
    id: AssetId,
) -> (Option<GpuTextureId>, bool) {
    let atlas = cache
        .sprites
        .values()
        .find(|sprite| sprite.atlas().id() == id)
        .and_then(|sprite| canonical(server, acacia_render2d::engine::sprite_atlas_handle(sprite)).get())
        .or_else(|| canonical(server, &Handle::<TextureAtlas>::new(id)).get());
    let Some(atlas) = atlas else {
        return (None, false);
    };
    let handle = acacia_render2d::engine::atlas_gpu_texture(&atlas).or_else(|| {
        image_handle_texture(
            gpu,
            textures,
            resources,
            server,
            acacia_render2d::engine::atlas_texture(&atlas)?,
            false,
        )
    });
    (
        handle,
        acacia_render2d::engine::atlas_alpha_mode(&atlas) == SpriteAlphaEncoding::Premultiplied,
    )
}
