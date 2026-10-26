use super::*;
use acacia_gpu::TexturePool;
use acacia_render::camera::{CameraClearMode, CurrentRenderCameraOutput};
use acacia_render::view_history::{
    CurrentViewHistory, ViewHistoryStore, ViewKey, ViewShape, ViewTarget,
};
use std::sync::Arc;

fn history(
    store: &mut ViewHistoryStore,
    pool: &mut TexturePool,
    target: u64,
) -> CurrentViewHistory {
    store.begin(
        ViewKey {
            camera: None,
            kind: None,
            target: ViewTarget::Texture(target),
        },
        ViewShape {
            render_size: (64, 64),
            output_size: (64, 64),
            renderer: None,
        },
        None,
        pool,
    )
}

fn output_scope(world: &mut World) {
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: Default::default(),
        pre_exposure: 1.0,
        capture: false,
        motion_vectors: false,
        jitters: false,
    });
}

#[test]
fn output_stream_families_follow_actual_history_and_scope() {
    let mut world = World::new();
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    assert!(output_uniform_streams(&world).is_none());
    world.insert_resource(history(&mut store, &mut pool, 1));
    assert!(output_uniform_streams(&world).is_none());
    output_scope(&mut world);
    let first = output_uniform_streams(&world).unwrap();
    world.insert_resource(history(&mut store, &mut pool, 2));
    let second = output_uniform_streams(&world).unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    world.insert_resource(history(&mut store, &mut pool, 1));
    let first_again = output_uniform_streams(&world).unwrap();
    assert!(Arc::ptr_eq(&first, &first_again));
    world.remove_resource::<CurrentRenderCameraOutput>();
    assert!(output_uniform_streams(&world).is_none());
}

#[test]
fn output_stream_family_retires_when_its_real_view_is_forgotten() {
    let mut world = World::new();
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    world.insert_resource(history(&mut store, &mut pool, 1));
    output_scope(&mut world);
    let family = output_uniform_streams(&world).unwrap();
    let weak = Arc::downgrade(&family);
    world.remove_resource::<CurrentViewHistory>();
    drop(family);
    store.end_frame(&mut pool);
    assert!(weak.upgrade().is_some());
    store.end_frame(&mut pool);
    assert!(weak.upgrade().is_none());
}
