use super::*;

/// Knobs for [`setup_world`]. Defaults describe a single flat tile with no
/// layers (the cheapest renderable terrain).
pub(super) struct SetupOpts {
    /// Heightmap resolution (vertices per edge). Spec wants `2^n+1`.
    pub(super) resolution: u32,
    /// Raw `R32Float` heightmap bytes; length `resolution^2 * 4`.
    pub(super) heightmap: Vec<u8>,
    pub(super) tile_world_size: f32,
    pub(super) height_range: (f32, f32),
    pub(super) clipmap_levels: u32,
    pub(super) clipmap_base_resolution: u32,
    /// Material layers (drives `frame.num_layers`). Albedo handles are
    /// synthetic — tests fill the layer texture directly via
    /// `layer_albedo_fill` instead of running the asset-backed upload.
    pub(super) layers: Vec<TerrainLayer>,
    /// Per-chunk splatmap bytes (RGBA8, length `resolution^2 * 4` each).
    pub(super) splatmaps: Vec<Vec<u8>>,
    /// Hole mask; `None` means all-solid.
    pub(super) hole_mask: Option<HoleMask>,
    /// Solid RGBA color written into `layer_albedo` slot 0 after upload,
    /// so a layer renders a known color without the asset pipeline.
    pub(super) layer_albedo_fill: Option<[u8; 4]>,
    /// Two-tone layer albedo (top half / bottom half) — used to make
    /// triplanar vs planar sampling produce visibly different pixels.
    /// Takes precedence over `layer_albedo_fill` when set.
    pub(super) layer_albedo_two_tone: Option<([u8; 4], [u8; 4])>,
    /// Optional override for the derived per-vertex normal map bytes (RGBA8,
    /// `resolution^2 * 4`). When absent, the fixture uses the canonical normal
    /// map rebuilt from `heightmap`.
    pub(super) normal_map: Option<Vec<u8>>,
    /// Runtime render toggles (triplanar / inline debug overlay). Inserted
    /// as a world resource when set; absent means spec defaults.
    pub(super) render_settings: Option<TerrainRenderSettings>,
}

impl Default for SetupOpts {
    fn default() -> Self {
        let resolution = 17;
        Self {
            resolution,
            heightmap: flat_heightmap(resolution, 0.0),
            tile_world_size: 64.0,
            height_range: (0.0, 8.0),
            clipmap_levels: 1,
            clipmap_base_resolution: 16,
            layers: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: None,
            layer_albedo_fill: None,
            layer_albedo_two_tone: None,
            normal_map: None,
            render_settings: None,
        }
    }
}

/// Build an `R32Float` heightmap that ramps linearly along +X from 0 to
/// `max_height`, producing a gentle slope across the whole tile.
pub(super) fn ramp_heightmap(resolution: u32, max_height: f32) -> Vec<u8> {
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _y in 0..resolution {
        for x in 0..resolution {
            let h = (x as f32 / (resolution - 1) as f32) * max_height;
            v.extend_from_slice(&h.to_le_bytes());
        }
    }
    v
}

/// Build an explicit RGBA8 normal-map override containing a constant
/// world-space normal (`(n + 1) / 2 * 255`, alpha 255), `resolution^2` texels.
pub(super) fn normal_map_constant(resolution: u32, n: [f32; 3]) -> Option<Vec<u8>> {
    let enc = |c: f32| (((c * 0.5) + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    let texel = [enc(n[0]), enc(n[1]), enc(n[2]), 255u8];
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _ in 0..(resolution * resolution) {
        v.extend_from_slice(&texel);
    }
    Some(v)
}

/// Build an `R32Float` heightmap of constant height.
fn flat_heightmap(resolution: u32, height: f32) -> Vec<u8> {
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _ in 0..(resolution * resolution) {
        v.extend_from_slice(&height.to_le_bytes());
    }
    v
}

/// Spawn a terrain + one active tile + a top-down orthographic camera,
/// insert the render resources, and run the upload + view systems. Returns
/// the world (with `gpu` inserted as a resource) and the terrain entity.
pub(super) fn setup_world(gpu: GpuDevice, opts: SetupOpts) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Parent>("Parent");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let settings = RenderTargetSettings::default();
    let mut render_resources =
        TerrainRenderResources::from_device(gpu.device(), &settings, TextureFormat::Rgba8UnormSrgb);
    let _ = render_resources.grid_mesh_for(gpu.device(), opts.clipmap_base_resolution);

    let alloc = TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: opts.resolution,
        splatmap_resolution: opts.resolution,
        layer_resolution: 64,
        layer_capacity: opts.layers.len().max(1) as u32,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let terrain_textures = allocate_terrain_textures(gpu.device(), alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(terrain_textures, alloc);

    let terrain_data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: opts.tile_world_size,
        height_range: opts.height_range,
        heightmap_resolution: opts.resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: opts.resolution,
        layers: opts.layers,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);

    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: opts.tile_world_size,
            world_origin_xz: Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: opts.clipmap_levels,
            clipmap_base_resolution: opts.clipmap_base_resolution,
            collision_resolution: 0,
        },
    );
    world.add_component(terrain_entity, storage);

    let normal_map_override = opts.normal_map;
    let mut tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: opts.heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: opts.splatmaps,
        hole_mask: opts
            .hole_mask
            .unwrap_or_else(|| HoleMask::new(opts.resolution)),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    crate::tile_loader::rebuild_derived_tile_data(
        &mut tile_data,
        HeightmapFormat::R32Float,
        opts.height_range,
        opts.tile_world_size,
    )
    .expect("GPU golden fixture must build canonical derived terrain data");
    if let Some(normal_map) = normal_map_override {
        tile_data.normal_map = normal_map;
    }
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));

    let camera_entity = world.spawn();
    let half = opts.tile_world_size * 0.625;
    let camera = Camera3D {
        projection: Projection::Orthographic {
            left: -half,
            right: half,
            bottom: -half,
            top: half,
            near: 0.1,
            far: opts.tile_world_size * 2.0,
        },
        priority: 0,
        enabled: true,
        render_type: CameraRenderType::Base,
        ..Camera3D::default()
    };
    let centre = opts.tile_world_size * 0.5;
    let camera_transform = GlobalTransform3D {
        position: Vec3::new(centre, opts.tile_world_size, centre),
        rotation: glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
            * glam::Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
    let shadow_view_proj = camera.projection_matrix() * camera.view_matrix(&camera_transform);
    world.add_component(camera_entity, camera);
    world.add_component(camera_entity, camera_transform);

    world.insert_resource(gpu);
    world.insert_resource(settings);
    world.insert_resource(render_resources);
    world.insert_resource(ShadowState {
        cascades: vec![CascadeData {
            view_proj: shadow_view_proj,
            split_depth: opts.tile_world_size * 2.0,
            viewport: [0, 0, 128, 128],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        }],
        ..ShadowState::default()
    });
    if let Some(rs) = opts.render_settings {
        world.insert_resource(rs);
    }

    upload_active_tiles_system(&mut world);

    // Fill the first layer's albedo slot with a known color (the
    // asset-backed `upload_terrain_layer_textures_system` needs a real
    // image asset; tests bypass it with a direct queue write). Two-tone
    // takes precedence so triplanar tests get spatial variation.
    if opts.layer_albedo_fill.is_some() || opts.layer_albedo_two_tone.is_some() {
        let gpu_ref = world.get_resource::<GpuDevice>().unwrap();
        let storage = world
            .get_component::<TerrainGpuStorage>(terrain_entity)
            .unwrap();
        let textures = storage.textures().unwrap();
        let res = textures.layer_resolution;
        let mut bytes = Vec::with_capacity((res * res * 4) as usize);
        for y in 0..res {
            for _x in 0..res {
                let texel = match opts.layer_albedo_two_tone {
                    Some((top, bottom)) => {
                        if y < res / 2 {
                            top
                        } else {
                            bottom
                        }
                    }
                    None => opts.layer_albedo_fill.unwrap(),
                };
                bytes.extend_from_slice(&texel);
            }
        }
        gpu_ref.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &textures.layer_albedo,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(res * 4),
                rows_per_image: Some(res),
            },
            wgpu::Extent3d {
                width: res,
                height: res,
                depth_or_array_layers: 1,
            },
        );
        gpu_ref
            .device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
    }

    prepare_terrain_view_uniform_system(&mut world);

    (world, terrain_entity)
}
