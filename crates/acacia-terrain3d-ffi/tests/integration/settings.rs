// -----------------------------------------------------------------
// Terrain3D settings (acacia_terrain3d_get_settings / _set_settings)
// -----------------------------------------------------------------

/// Heightmap resolution of the settings terrain: large enough to admit
/// a 32-vertex collider, small enough to reject a 64-vertex one.
const SETTINGS_HEIGHTMAP_RESOLUTION: u32 = 33;

/// A terrain whose component holds the harness defaults plus
/// `auto_save`, so a write that drops the editor-only flag is caught.
fn spawn_settings_terrain(world: &mut World) -> Entity {
    let terrain = spawn_empty_terrain(
        world,
        HeightmapFormat::R16Unorm,
        SETTINGS_HEIGHTMAP_RESOLUTION,
    );
    let mut terrain_comp = world
        .get_component_mut::<Terrain3D>(terrain)
        .expect("terrain component");
    set_terrain_auto_save(&mut terrain_comp, true);
    terrain
}

fn settings_written() -> FfiTerrainSettings {
    FfiTerrainSettings {
        clipmap_levels: 3,
        clipmap_base_resolution: 48,
        collision_resolution: 32,
        load_distance: 250.0,
        hysteresis_margin: 16.0,
        memory_budget_mb: 256,
        max_concurrent_loads: 2,
        mip_streaming: 0,
    }
}

fn read_settings(entity: FfiEntity) -> Result<FfiTerrainSettings, StatusCode> {
    let mut out = Slot::new(FfiTerrainSettings {
        clipmap_levels: 0,
        clipmap_base_resolution: 0,
        collision_resolution: 0,
        load_distance: f32::NAN,
        hysteresis_margin: f32::NAN,
        memory_budget_mb: 0,
        max_concurrent_loads: 0,
        mip_streaming: 0,
    });
    match acacia_terrain3d_get_settings(entity, out.out()) {
        StatusCode::Ok => Ok(out.get()),
        other => Err(other),
    }
}

fn component_settings(world: &World, terrain: Entity) -> (u32, u32, u32, StreamingConfig, bool) {
    let terrain = world.get_component::<Terrain3D>(terrain).expect("terrain");
    (
        terrain.clipmap_levels(),
        terrain.clipmap_base_resolution(),
        terrain.collision_resolution(),
        terrain.streaming_config(),
        terrain_auto_save(&terrain),
    )
}

/// The streaming settings `settings_written` holds, over the terrain's
/// `before` streaming settings.
fn streaming_written(before: StreamingConfig) -> StreamingConfig {
    let mut streaming = before;
    streaming.load_distance = 250.0;
    streaming.hysteresis_margin = 16.0;
    streaming.memory_budget_mb = 256;
    streaming.max_concurrent_loads = 2;
    streaming.mip_streaming = false;
    streaming
}

#[test]
fn settings_read_and_write_the_terrain_component() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain = spawn_settings_terrain(&mut world);
    let before = component_settings(&world, terrain);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain);

        assert_eq!(
            read_settings(entity),
            Ok(FfiTerrainSettings {
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
                load_distance: 1_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                max_concurrent_loads: u32::MAX,
                mip_streaming: 1,
            }),
            "a read must report the component's settings",
        );
        let written = settings_written();
        assert_eq!(
            acacia_terrain3d_set_settings(entity, Some(&written)),
            StatusCode::Ok
        );
        assert_eq!(read_settings(entity), Ok(written));
    });
    assert_eq!(
        component_settings(&world, terrain),
        (3, 48, 32, streaming_written(before.3), true),
        "the write must land on the component and keep auto_save",
    );
}

#[test]
fn settings_write_rejects_out_of_range_values_and_changes_nothing() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain = spawn_settings_terrain(&mut world);
    let before = component_settings(&world, terrain);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain);

        type Corrupt = fn(&mut FfiTerrainSettings);
        let rejected: [(&str, Corrupt); 14] = [
            ("no clipmap levels", |s| s.clipmap_levels = 0),
            ("too many clipmap levels", |s| s.clipmap_levels = 17),
            ("base resolution below 2", |s| s.clipmap_base_resolution = 1),
            ("base resolution above 1024", |s| {
                s.clipmap_base_resolution = 1025
            }),
            ("collider below 8", |s| s.collision_resolution = 4),
            ("collider not a power of two", |s| {
                s.collision_resolution = 12
            }),
            ("collider above the heightmap", |s| {
                s.collision_resolution = 64
            }),
            ("NaN load distance", |s| s.load_distance = f32::NAN),
            ("negative load distance", |s| s.load_distance = -1.0),
            ("infinite hysteresis", |s| {
                s.hysteresis_margin = f32::INFINITY
            }),
            ("negative hysteresis", |s| s.hysteresis_margin = -1.0),
            ("overflowing unload distance", |s| {
                s.load_distance = f32::MAX;
                s.hysteresis_margin = f32::MAX;
            }),
            ("infinite load distance", |s| {
                s.load_distance = f32::INFINITY
            }),
            ("no load slots", |s| s.max_concurrent_loads = 0),
        ];
        for (case, corrupt) in rejected {
            let mut settings = settings_written();
            corrupt(&mut settings);
            assert_eq!(
                acacia_terrain3d_set_settings(entity, Some(&settings)),
                StatusCode::InvalidArgument,
                "{case} must be rejected",
            );
        }
    });
    assert_eq!(
        component_settings(&world, terrain),
        before,
        "a rejected write must leave the component unchanged",
    );
}

#[test]
fn settings_report_missing_terrain_dead_entity_and_null_pointers() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain = spawn_settings_terrain(&mut world);
    let bare = world.spawn();
    with_scoped_world(&mut world, || {
        let written = settings_written();

        let bare = FfiEntity::from(bare);
        assert_eq!(read_settings(bare), Err(StatusCode::ComponentNotFound));
        assert_eq!(
            acacia_terrain3d_set_settings(bare, Some(&written)),
            StatusCode::ComponentNotFound
        );
        let dead = FfiEntity::from(Entity::new(99_999, 1));
        assert_eq!(read_settings(dead), Err(StatusCode::EntityDead));
        assert_eq!(
            acacia_terrain3d_set_settings(dead, Some(&written)),
            StatusCode::EntityDead
        );
        let entity = FfiEntity::from(terrain);
        assert_eq!(
            acacia_terrain3d_get_settings(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_terrain3d_set_settings(entity, None),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn deferred_settings_write_reads_through_and_lands_on_flush() {
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
        flush_core_commands,
    };

    let mut world = World::new();
    register_components(&mut world);
    let terrain = spawn_settings_terrain(&mut world);
    let before = component_settings(&world, terrain);
    with_scoped_world(&mut world, || {
        let entity = FfiEntity::from(terrain);

        enter_deferred();
        begin_script_overlay();
        let written = settings_written();
        assert_eq!(
            acacia_terrain3d_set_settings(entity, Some(&written)),
            StatusCode::Ok
        );
        assert_eq!(
            read_settings(entity),
            Ok(written),
            "a read in the same callback must see the queued write",
        );
        end_script_overlay();
        exit_deferred();
    });
    assert_eq!(
        component_settings(&world, terrain),
        before,
        "a deferred write must wait for the flush",
    );

    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    clear_commands();
    let (levels, base, collision, streaming, auto_save) = component_settings(&world, terrain);
    assert_eq!((levels, base, collision), (3, 48, 32));
    assert_eq!(streaming.load_distance, 250.0);
    assert!(auto_save, "the flushed write must keep auto_save");
}
