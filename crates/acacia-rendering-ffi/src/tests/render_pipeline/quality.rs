use acacia_ecs::World;
use acacia_loader::{BakedQualityLevel, RendererManifest};
use acacia_render::config::assemble_renderers;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

/// A world whose renderers were assembled from a manifest with two quality
/// levels, at the settings' own.
fn assembled_world() -> World {
    let manifest = RendererManifest {
        quality_levels: vec![BakedQualityLevel::default(), BakedQualityLevel::default()],
        ..RendererManifest::default()
    };
    let mut world = World::new();
    let mut renderers = CameraRenderers::default();
    renderers.set_quality_level(None).unwrap();
    world.insert_resource(renderers);
    assemble_renderers(&mut world, &manifest).unwrap();
    world
}

#[test]
fn the_quality_level_reads_back_what_was_set_and_minus_one_for_none() {
    let mut world = assembled_world();

    enter_world(&mut world, |_| {
        assert_eq!(acacia_render_pipeline_get_quality_level(), -1);
        assert_eq!(acacia_render_pipeline_set_quality_level(1), StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_quality_level(), 1);
        assert_eq!(acacia_render_pipeline_set_quality_level(-1), StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_quality_level(), -1);
    })
    .expect("no world is bound");
}

#[test]
fn a_level_the_renderers_do_not_have_is_an_invalid_argument() {
    let mut world = assembled_world();

    enter_world(&mut world, |_| {
        for level in [2, -2, i32::MIN] {
            assert_eq!(
                acacia_render_pipeline_set_quality_level(level),
                StatusCode::InvalidArgument,
                "{level}"
            );
            assert!(!peek_last_error().is_empty(), "{level}");
        }
        assert_eq!(acacia_render_pipeline_get_quality_level(), -1);
    })
    .expect("no world is bound");
}

#[test]
fn renderers_not_yet_assembled_have_no_quality_level() {
    let mut world = World::new();

    enter_world(&mut world, |_| {
        assert_eq!(acacia_render_pipeline_get_quality_level(), -1);
        assert_eq!(acacia_render_pipeline_set_quality_level(0), StatusCode::NotReady);
    })
    .expect("no world is bound");
}

#[test]
fn without_a_world_the_quality_level_cannot_be_read_or_set() {
    assert_eq!(acacia_render_pipeline_get_quality_level(), -1);
    assert_eq!(acacia_render_pipeline_set_quality_level(0), StatusCode::InternalError);
}
