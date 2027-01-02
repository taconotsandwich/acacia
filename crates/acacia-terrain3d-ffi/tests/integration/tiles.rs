#[test]
fn create_tile_fills_empty_cell_and_marks_active_scripted() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);

        let heights = ramp_heights(res, 1.0);
        // SAFETY: `heights` holds the floats the call names; both empty channels are null with a
        // zero length.
        let status = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        // Release the FFI world borrow before inspecting the world.
    });
    let (state, scripted, dirty) = tile_snapshot(&world, terrain_entity);
    assert_eq!(state, TileState::Active, "created tile must be Active");
    assert!(scripted, "created tile must be marked scripted");
    assert_eq!(
        dirty,
        Some(TexelRect::full(res)),
        "whole-tile dirty region drives the first upload",
    );
}

#[test]
fn create_tile_on_occupied_cell_is_already_exists() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity); // occupy cell (0,0)
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);

        let heights = ramp_heights(res, 1.0);
        // SAFETY: `heights` holds the floats the call names; both empty channels are null with a
        // zero length.
        let status = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::AlreadyExists);
    });
}

#[test]
fn create_tile_rejects_out_of_grid_and_short_heights() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let heights = ramp_heights(res, 1.0);

        // Coordinate outside the 1x1 grid.
        // SAFETY: `heights` holds the floats the call names; both empty channels are null with a
        // zero length.
        let oob = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                5,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(oob, StatusCode::InvalidArgument);

        // Heights too short for resolution^2.
        // SAFETY: `heights` holds more floats than the call names; both empty channels are null
        // with a zero length.
        let short = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                (heights.len() - 1) as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(short, StatusCode::InvalidArgument);
    });
}

#[test]
fn create_tile_rejects_mismatched_optional_channels() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let heights = ramp_heights(res, 1.0);

        // Splats present but wrong length (not the RGBA8 splat blob).
        let bad_splats = [0u8; 3];
        // SAFETY: each non-null buffer holds the elements the call names; the empty holes channel
        // is null with a zero length.
        let status = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                bad_splats.as_ptr(),
                bad_splats.len() as u32,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        // Holes present but wrong length.
        let bad_holes = [0u8; 3];
        // SAFETY: each non-null buffer holds the elements the call names; the empty splats channel
        // is null with a zero length.
        let status = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                bad_holes.as_ptr(),
                bad_holes.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

/// Round-trip: create a tile from a ramp, read the whole region
/// back, and assert every texel survives the encode/decode for both
/// heightmap formats.
#[test]
fn create_then_read_heights_round_trips_both_formats() {
    for format in [HeightmapFormat::R16Unorm, HeightmapFormat::R32Float] {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, format, res);
        with_scoped_world(&mut world, || {
            let entity = FfiEntity::from(terrain_entity);

            // Heights inside the (0, 100) range so R16Unorm quantisation
            // stays small.
            let heights: Vec<f32> = (0..(res * res)).map(|i| i as f32 * 5.0).collect();
            // SAFETY: `heights` holds the floats the call names; both empty channels are null with
            // a zero length.
            let status = unsafe {
                acacia_terrain3d_create_tile(
                    entity,
                    0,
                    0,
                    heights.as_ptr(),
                    heights.len() as u32,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(status, StatusCode::Ok, "create failed for {format:?}");

            let mut out = vec![0.0f32; (res * res) as usize];
            // SAFETY: `out` holds the writable floats the call names.
            let status = unsafe {
                acacia_terrain3d_read_heights(
                    entity,
                    0,
                    0,
                    0,
                    0,
                    res,
                    res,
                    out.as_mut_ptr(),
                    out.len() as u32,
                )
            };
            assert_eq!(status, StatusCode::Ok, "read failed for {format:?}");

            // R16Unorm quantises to 1/65535 of the 100-unit range
            // (~1.5e-3); R32Float is exact.
            let tol = match format {
                HeightmapFormat::R16Unorm => 0.01,
                HeightmapFormat::R32Float => 0.0,
            };
            for (i, (got, want)) in out.iter().zip(heights.iter()).enumerate() {
                assert!(
                    (got - want).abs() <= tol,
                    "texel {i} mismatch for {format:?}: got {got}, want {want}",
                );
            }
        });
    }
}

#[test]
fn write_heights_marks_only_the_written_region_dirty() {
    let res = 8u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);

        create_scripted_tile(entity, res);

        // Overwrite a 2x2 sub-rect at (1, 1) with a constant.
        let region_heights = [42.0f32; 4];
        // SAFETY: `region_heights` holds the floats the call names.
        let status = unsafe {
            acacia_terrain3d_write_heights(
                entity,
                0,
                0,
                1,
                1,
                2,
                2,
                region_heights.as_ptr(),
                region_heights.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        // Read the 2x2 rect back through the FFI (still holding the
        // world borrow): every texel is 42.
        let mut out = vec![0.0f32; 4];
        // SAFETY: `out` holds the writable floats the call names.
        let status = unsafe {
            acacia_terrain3d_read_heights(
                entity,
                0,
                0,
                1,
                1,
                2,
                2,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(out.iter().all(|h| (*h - 42.0).abs() < 1e-4), "got {out:?}");

        // Release the world borrow, then inspect the dirty region. It is
        // the union of the create (full tile) and the 2x2 write, so the
        // written rect must be contained.
    });
    let (_state, _scripted, dirty) = tile_snapshot(&world, terrain_entity);
    let dirty = dirty.expect("write must leave a dirty region");
    assert!(dirty.x <= 1 && dirty.y <= 1 && dirty.x_end() >= 3 && dirty.y_end() >= 3);
}

#[test]
fn write_heights_rejects_region_outside_tile() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        create_scripted_tile(entity, res);
        // Region (3,3)+2x2 spills past the 4x4 tile.
        let region_heights = [1.0f32; 4];
        // SAFETY: `region_heights` holds the floats the call names.
        let status = unsafe {
            acacia_terrain3d_write_heights(
                entity,
                0,
                0,
                3,
                3,
                2,
                2,
                region_heights.as_ptr(),
                region_heights.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

#[test]
fn write_and_read_heights_require_resident_tile() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    // Empty cell: no resident tile.
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);

        let region_heights = [1.0f32; 4];
        // SAFETY: `region_heights` holds the floats the call names.
        let write = unsafe {
            acacia_terrain3d_write_heights(
                entity,
                0,
                0,
                0,
                0,
                2,
                2,
                region_heights.as_ptr(),
                region_heights.len() as u32,
            )
        };
        assert_eq!(write, StatusCode::InvalidHandle);

        let mut out = vec![0.0f32; 4];
        // SAFETY: `out` holds the writable floats the call names.
        let read = unsafe {
            acacia_terrain3d_read_heights(
                entity,
                0,
                0,
                0,
                0,
                2,
                2,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        assert_eq!(read, StatusCode::InvalidHandle);
    });
}

#[test]
fn update_tile_replaces_resident_content() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);

        create_scripted_tile(entity, res);

        let replacement = vec![7.0f32; (res * res) as usize];
        // SAFETY: `replacement` holds the floats the call names; both empty channels are null with
        // a zero length.
        let status = unsafe {
            acacia_terrain3d_update_tile(
                entity,
                0,
                0,
                replacement.as_ptr(),
                replacement.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut out = vec![0.0f32; (res * res) as usize];
        // SAFETY: `out` holds the writable floats the call names.
        unsafe {
            acacia_terrain3d_read_heights(
                entity,
                0,
                0,
                0,
                0,
                res,
                res,
                out.as_mut_ptr(),
                out.len() as u32,
            );
        }
        assert!(out.iter().all(|h| (*h - 7.0).abs() < 1e-4), "got {out:?}");
    });
}

#[test]
fn update_tile_on_empty_cell_is_invalid_handle() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let heights = ramp_heights(res, 1.0);
        // SAFETY: `heights` holds the floats the call names; both empty channels are null with a
        // zero length.
        let status = unsafe {
            acacia_terrain3d_update_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::InvalidHandle);
    });
}

#[test]
fn get_tile_state_reports_unloaded_then_active_then_unloaded() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);

        let mut state = Slot::new(u32::MAX);
        let status = acacia_terrain3d_get_tile_state(entity, 0, 0, state.out());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state.get(), 0, "empty cell reports Unloaded");

        create_scripted_tile(entity, res);
        let status = acacia_terrain3d_get_tile_state(entity, 0, 0, state.out());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state.get(), 3, "created tile reports Active");

        let status = acacia_terrain3d_release_tile(entity, 0, 0);
        assert_eq!(status, StatusCode::Ok);
        let status = acacia_terrain3d_get_tile_state(entity, 0, 0, state.out());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state.get(), 0, "released tile reports Unloaded");
    });
}

#[test]
fn release_tile_succeeds_without_gpu_release_queue() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, 4);
    assert!(world.get_resource::<TerrainGpuReleaseQueue>().is_none());

    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        create_scripted_tile(entity, 4);
        assert_eq!(acacia_terrain3d_release_tile(entity, 0, 0), StatusCode::Ok);
    });

    assert!(world.get_resource::<TerrainGpuReleaseQueue>().is_none());
    assert_eq!(tile_snapshot(&world, terrain_entity).0, TileState::Unloaded);
}

#[test]
fn release_tile_enqueues_render_cleanup_when_queue_is_installed() {
    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(TerrainGpuReleaseQueue::default());
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, 4);

    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        create_scripted_tile(entity, 4);
        assert_eq!(acacia_terrain3d_release_tile(entity, 0, 0), StatusCode::Ok);
    });

    let queued = world
        .get_resource_mut::<TerrainGpuReleaseQueue>()
        .expect("render cleanup queue should remain installed")
        .drain();
    assert_eq!(queued, [(terrain_entity, UVec2::ZERO)]);
}

#[test]
fn release_tile_only_evicts_scripted_tiles() {
    let mut world = World::new();
    register_components(&mut world);
    // spawn_active_tile seeds a non-scripted Active tile at (0,0).
    let terrain_entity = spawn_terrain(&mut world);
    spawn_active_tile(&mut world, terrain_entity);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);

        let status = acacia_terrain3d_release_tile(entity, 0, 0);
        assert_eq!(
            status,
            StatusCode::InvalidHandle,
            "release must refuse to evict a streamed (non-scripted) tile",
        );

        // The streamed tile is untouched.
    });
    let (state, scripted, _) = tile_snapshot(&world, terrain_entity);
    assert_eq!(state, TileState::Active);
    assert!(!scripted);
}

#[test]
fn release_tile_on_empty_cell_is_invalid_handle() {
    let res = 4u32;
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let status = acacia_terrain3d_release_tile(entity, 0, 0);
        assert_eq!(status, StatusCode::InvalidHandle);
    });
}

/// Determinism: encoding the same heights through `CreateTile`
/// produces a byte-identical heightmap blob across independent runs,
/// for both formats. The content path must be a pure function of the
/// inputs (no timestamps, no allocation-address leakage, etc).
#[test]
fn create_tile_blob_is_byte_identical_across_runs() {
    for format in [HeightmapFormat::R16Unorm, HeightmapFormat::R32Float] {
        let res = 8u32;
        let heights: Vec<f32> = (0..(res * res)).map(|i| (i as f32) * 0.37 + 1.0).collect();

        let encode = || -> Vec<u8> {
            let mut world = World::new();
            register_components(&mut world);
            let terrain_entity = spawn_empty_terrain(&mut world, format, res);
            with_scoped_world(&mut world, || {
                let entity = FfiEntity::from(terrain_entity);
                // SAFETY: `heights` holds the floats the call names; both empty channels are null
                // with a zero length.
                let status = unsafe {
                    acacia_terrain3d_create_tile(
                        entity,
                        0,
                        0,
                        heights.as_ptr(),
                        heights.len() as u32,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        0,
                    )
                };
                assert_eq!(status, StatusCode::Ok);
                // Release the FFI world borrow before reading components.
            });
            let child = world
                .get_component::<Children>(terrain_entity)
                .and_then(|c| c.0.first().copied())
                .unwrap();
            let handle = world
                .get_component::<TerrainTile>(child)
                .unwrap()
                .tile_data
                .clone()
                .unwrap();
            acacia_terrain::engine::terrain3d::terrain_tile_data_heightmap(&handle.get().unwrap()).to_vec()
        };

        let first = encode();
        let second = encode();
        assert_eq!(
            first, second,
            "heightmap blob must be byte-identical for {format:?}",
        );
        // And it must match the shared sculpt-path encoder directly.
        let mut reference = vec![0u8; first.len()];
        write_heights_region(
            &mut reference,
            format,
            res,
            (0.0, 100.0),
            TexelRect::full(res),
            &heights,
        );
        assert_eq!(
            first, reference,
            "FFI blob must equal the shared encoder output for {format:?}",
        );
    }
}

#[test]
fn create_tile_on_asset_listed_cell_is_already_exists() {
    let res = 4u32;
    let listed_tile_id = AssetId::new();
    let data = acacia_terrain::engine::terrain3d::new_terrain_data(
        acacia_terrain::engine::terrain3d::TerrainDataFields {
            grid_size: UVec2::new(2, 1),
            tile_world_size: 4.0,
            height_range: (0.0, 100.0),
            heightmap_resolution: res,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: res,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tiles: std::collections::BTreeMap::from([([0, 0], listed_tile_id)]),
        },
    );
    let data_handle = Handle::from_loaded(AssetId::new(), std::sync::Arc::new(data));
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, Terrain3D::default().with_terrain_data_handle(data_handle));

    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let heights = vec![12.0f32; (res * res) as usize];
        // SAFETY: `heights` holds the floats the call names; optional channels are null/0.
        let listed = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(listed, StatusCode::AlreadyExists);

        // Unlisted cell (1, 0) succeeds.
        // SAFETY: `heights` holds the floats the call names; optional channels are null/0.
        let unlisted = unsafe {
            acacia_terrain3d_create_tile(
                entity,
                1,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(unlisted, StatusCode::Ok);
    });
}

#[test]
fn update_tile_on_asset_listed_cell_changes_running_copy_only() {
    let res = 4u32;
    let listed_tile_id = AssetId::new();
    let data = acacia_terrain::engine::terrain3d::new_terrain_data(
        acacia_terrain::engine::terrain3d::TerrainDataFields {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 4.0,
            height_range: (0.0, 100.0),
            heightmap_resolution: res,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: res,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tiles: std::collections::BTreeMap::from([([0, 0], listed_tile_id)]),
        },
    );
    let data_handle = Handle::from_loaded(AssetId::new(), std::sync::Arc::new(data));
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, Terrain3D::default().with_terrain_data_handle(data_handle));

    let mut original_bytes = Vec::with_capacity((res * res * 4) as usize);
    for _ in 0..(res * res) {
        original_bytes.extend_from_slice(&5.0f32.to_le_bytes());
    }
    let shared_tile = Handle::from_loaded(
        listed_tile_id,
        std::sync::Arc::new(acacia_terrain::engine::terrain3d::new_terrain_tile_data(
            acacia_terrain::engine::terrain3d::TerrainTileDataFields {
                coord: UVec2::ZERO,
                heightmap: original_bytes,
                heightmap_mips: Vec::new(),
                splatmaps: Vec::new(),
                hole_mask: HoleMask::new(res),
                detail_density: vec![0u8; (res * res) as usize],
                normal_map: Vec::new(),
            },
        )),
    );
    let child = world.spawn();
    world.add_component(
        child,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(shared_tile.clone()),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.set_parent(child, terrain_entity);

    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain_entity);
        let replacement = vec![44.0f32; (res * res) as usize];
        // SAFETY: `replacement` holds the floats the call names; optional channels are null/0.
        let status = unsafe {
            acacia_terrain3d_update_tile(
                entity,
                0,
                0,
                replacement.as_ptr(),
                replacement.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(sample_height_value(entity, 2.0, 2.0), Ok(44.0));
    });

    let shared_data = shared_tile.get().unwrap();
    let orig_bytes = acacia_terrain::engine::terrain3d::terrain_tile_data_heightmap(&shared_data);
    let orig_h = f32::from_le_bytes(orig_bytes[0..4].try_into().unwrap());
    assert_eq!(orig_h, 5.0, "shared AssetServer tile handle must stay unchanged");
    assert!(!world.get_component::<TerrainTile>(child).unwrap().scripted);
}
