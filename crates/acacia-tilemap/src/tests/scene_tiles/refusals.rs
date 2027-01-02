use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::Vector2Int;
use std::sync::{Arc, Mutex};

use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};

use super::*;

#[derive(Default)]
struct MessageVisitor(String);

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

struct ErrorCapture(Arc<Mutex<Vec<String>>>);

impl Subscriber for ErrorCapture {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() == tracing::Level::ERROR
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        self.0.lock().unwrap().push(visitor.0);
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

fn capture_errors<R>(run: impl FnOnce() -> R) -> (R, Vec<String>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let out = acacia_tracing_test_support::with_subscriber(ErrorCapture(captured.clone()), run);
    let errors = captured.lock().unwrap().clone();
    (out, errors)
}

#[test]
fn a_scene_with_two_roots_is_refused_with_one_error_for_all_its_cells() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(2));
    let good = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(good), scene_tile(scene)]);
    let tilemap = spawn_tilemap(
        &mut app.world,
        tileset,
        IVec2::new(4, 1),
        vec![
            TileCell2D::new(1),
            TileCell2D::new(1),
            TileCell2D::new(0),
            TileCell2D::new(1),
        ],
    );

    let ((), errors) = capture_errors(|| {
        sync_tilemap_2d_scene_tiles_system(&mut app.world);
        sync_tilemap_2d_scene_tiles_system(&mut app.world);
    });

    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("tile 1 cannot spawn it as a scene tile"),
        "{errors:?}"
    );
    for x in [0, 1, 3] {
        assert_eq!(instance_at(&app.world, tilemap, IVec2::new(x, 0)), None);
    }
    assert_eq!(
        instance_roots(&app.world, tilemap).len(),
        1,
        "the good tile still spawns"
    );
    assert_eq!(app.world.collect_descendants(tilemap).len(), 2);
    let state = app.world.get_component::<TilemapSceneTileState2D>(tilemap).unwrap();
    assert_eq!(state.refused.iter().copied().collect::<Vec<_>>(), vec![1]);
    drop(state);

    let ((), errors) = capture_errors(|| {
        set_tile(&mut app.world, tilemap, IVec2::new(2, 0), TileCell2D::new(1));
        sync_tilemap_2d_scene_tiles_system(&mut app.world);
    });
    assert!(errors.is_empty(), "a refused tile is not tried again: {errors:?}");
    assert!(instance_roots(&app.world, tilemap).is_empty());
}

#[test]
fn a_scene_that_holds_its_own_tilemap_is_refused_and_not_followed() {
    let mut app = app();
    let scene = stage_scene(&mut app, &scene_file(1));
    let tileset = loaded_tileset(vec![scene_tile(scene)]);
    let outer = spawn_tilemap(&mut app.world, tileset.clone(), IVec2::ONE, vec![TileCell2D::new(0)]);
    sync_tilemap_2d_scene_tiles_system(&mut app.world);
    let root = instance_at(&app.world, outer, IVec2::ZERO).unwrap();
    let knob = app.world.collect_descendants(root)[0];
    let inner = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::new(2, 1)),
                vec![TileCell2D::new(0); 2],
            )
            .unwrap(),
        );
    app.world.add_component(knob, inner);
    let entities = app.world.alive_count();

    let ((), errors) = capture_errors(|| {
        for _ in 0..3 {
            sync_tilemap_2d_scene_tiles_system(&mut app.world);
        }
    });

    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("contains the tilemap that spawns it"), "{errors:?}");
    assert_eq!(instance_at(&app.world, knob, IVec2::ZERO), None);
    assert_eq!(instance_at(&app.world, knob, IVec2::new(1, 0)), None);
    assert!(app.world.collect_descendants(knob).is_empty());
    assert_eq!(app.world.alive_count(), entities);
    assert_eq!(instance_at(&app.world, outer, IVec2::ZERO), Some(root));
}

#[test]
fn a_scene_that_cannot_load_is_refused_once() {
    let mut app = app();
    let missing = AssetId::new();
    let tileset = loaded_tileset(vec![scene_tile(missing)]);
    let tilemap = spawn_tilemap(&mut app.world, tileset, IVec2::new(2, 1), vec![TileCell2D::new(0); 2]);

    let ((), errors) = capture_errors(|| {
        sync_tilemap_2d_scene_tiles_system(&mut app.world);
        sync_tilemap_2d_scene_tiles_system(&mut app.world);
    });

    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(instance_at(&app.world, tilemap, IVec2::ZERO), None);
    assert!(app.world.collect_descendants(tilemap).is_empty());
    assert!(
        app.world
            .get_component::<Tilemap2D>(tilemap)
            .unwrap()
            .scene_tiles()
            .is_settled()
    );
}
