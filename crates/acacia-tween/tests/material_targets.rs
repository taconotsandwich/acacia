#![cfg(feature = "material")]
#[path = "support/outcomes.rs"]
mod outcomes;
use outcomes::reported_outcome;
#[path = "../../acacia-rendering3d-ffi/src/tween_test_fixtures/material_scene.rs"]
mod scene;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_ecs::World;
use acacia_material::{AuthoredMaterialOverrideStore, AuthoredMaterialStore, MaterialStore, PbrMaterial};
use acacia_render::material::{MaterialPropertyKind as Kind, material_property_key};
use acacia_render3d::MaterialId;
use acacia_tween::engine::WorldTween;
use acacia_tween::{
    TweenBindings, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenPreview, TweenSettings,
    TweenTarget, TweenUpdatePhase, runtime,
};
use glam::Vec4;
#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}
fn scalar(id: MaterialId, name: &str, value: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::material_float(id, name).unwrap(),
        value,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn color(id: MaterialId, name: &str, value: Vec4) -> TweenClip {
    TweenClip::to(
        TweenTarget::material_color(id, name).unwrap(),
        value,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn roughness(world: &World, id: MaterialId, authored: bool) -> f32 {
    if authored {
        f32::from_bits(
            world
                .get_resource::<AuthoredMaterialStore>()
                .unwrap()
                .get(id)
                .unwrap()
                .uniform_words[0],
        )
    } else {
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<PbrMaterial>(id)
            .unwrap()
            .roughness()
    }
}
fn set_override(world: &mut World, id: MaterialId, name: &str, value: f32) {
    let signature = world
        .get_resource::<AuthoredMaterialStore>()
        .unwrap()
        .get(id)
        .unwrap()
        .binding_signature();
    if world.get_resource::<AuthoredMaterialOverrideStore>().is_none() {
        world.insert_resource(AuthoredMaterialOverrideStore::new());
    }
    world
        .get_resource_mut::<AuthoredMaterialOverrideStore>()
        .unwrap()
        .set_uniform(
            id,
            signature,
            material_property_key(name),
            Kind::Float,
            &[value.to_bits()],
        )
        .unwrap();
}

#[test]
fn sequences_capture_on_activation_and_write_actual_material_values() {
    for authored in [false, true] {
        for small in [false, true] {
            let mut world = World::new();
            let (builtin, project) = scene::install(&mut world);
            let id = if authored { project } else { builtin };
            let initial = roughness(&world, id, authored);
            let handle = acacia_tween::engine::clip_play(
                &scalar(id, "roughness", 1.).append(scalar(id, "roughness", 0.)).unwrap(),
                &mut world,
            )
            .unwrap();
            assert_eq!(roughness(&world, id, authored), initial);
            if authored {
                assert!(
                    world
                        .get_resource::<AuthoredMaterialOverrideStore>()
                        .unwrap()
                        .get(id)
                        .is_none()
                );
            }
            if small {
                for _ in 0..6 {
                    tick(&mut world, 0.25);
                }
            } else {
                tick(&mut world, 1.5);
            }
            assert_eq!(roughness(&world, id, authored), 0.5);
            tick(&mut world, 0.5);
            assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
            assert_eq!(roughness(&world, id, authored), 0.);
        }
    }
}

#[test]
fn rgba_and_rgb_have_explicit_alpha_semantics_and_type_validation() {
    let mut world = World::new();
    let (builtin, project) = scene::install(&mut world);
    for (id, rgba, rgb) in [(builtin, "base_color", "emissive_color"), (project, "tint", "glow")] {
        assert_eq!(
            acacia_tween::engine::clip_play(&scalar(id, rgba, 1.), &mut world).unwrap_err(),
            TweenError::TypeMismatch
        );
        assert_eq!(
            acacia_tween::engine::clip_play(&color(id, "roughness", Vec4::ONE), &mut world).unwrap_err(),
            TweenError::TypeMismatch
        );
        assert_eq!(
            acacia_tween::engine::clip_play(&color(id, rgb, Vec4::ZERO), &mut world).unwrap_err(),
            TweenError::InvalidValue
        );
        acacia_tween::engine::clip_play(
            &color(id, rgba, Vec4::ZERO).join(color(id, rgb, Vec4::ONE)).unwrap(),
            &mut world,
        )
        .unwrap();
    }
    tick(&mut world, 0.5);
    let builtins = world.get_resource::<MaterialStore>().unwrap();
    let pbr = builtins.get::<PbrMaterial>(builtin).unwrap();
    assert_eq!(pbr.base_color(), acacia_core::Color::new(0.5, 0.5, 0.5, 0.5));
    assert_eq!(pbr.emissive_color(), [0.5; 3]);
    let authored = world.get_resource::<AuthoredMaterialStore>().unwrap();
    let asset = authored.get(project).unwrap();
    assert_eq!(asset.uniform_words[1..5], [0.5f32.to_bits(); 4]);
    assert_eq!(asset.uniform_words[6..9], [0.5f32.to_bits(); 3]);
}

#[test]
fn removal_replacement_and_hot_reload_reap_paused_delayed_and_forced_playback() {
    for authored in [false, true] {
        for replace in [false, true] {
            for mode in 0..3 {
                for complete in [false, true] {
                    let mut world = World::new();
                    let (builtin, project) = scene::install(&mut world);
                    let id = if authored { project } else { builtin };
                    let handle = acacia_tween::engine::clip_play(
                        &scalar(id, "roughness", 1.)
                            .with(TweenSettings {
                                delay: if mode == 2 { 100. } else { 0. },
                                ..Default::default()
                            })
                            .unwrap(),
                        &mut world,
                    )
                    .unwrap();
                    if mode == 1 {
                        acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
                    }
                    if authored {
                        let mut store = world.get_resource_mut::<AuthoredMaterialStore>().unwrap();
                        if replace {
                            store.insert(id, scene::authored());
                        } else {
                            store.retain(|_| false);
                        }
                    } else {
                        let mut store = world.get_resource_mut::<MaterialStore>().unwrap();
                        if replace {
                            store.insert(id, PbrMaterial::default());
                        } else {
                            store.remove(id);
                        }
                    }
                    if complete {
                        acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
                    } else {
                        tick(&mut world, 0.1);
                    }
                    let outcome = if authored && replace {
                        TweenOutcome::BindingInvalidated
                    } else {
                        TweenOutcome::TargetDestroyed
                    };
                    assert_eq!(reported_outcome(&mut world, &handle), outcome);
                }
            }
        }
    }
}

#[test]
fn preview_restores_override_presence_and_preserves_unrelated_properties() {
    for overridden in [false, true] {
        let mut world = World::new();
        let (_, id) = scene::install(&mut world);
        set_override(&mut world, id, "other", 0.125);
        if overridden {
            set_override(&mut world, id, "roughness", 0.5);
        }
        let clip = scalar(id, "roughness", 1.);
        {
            let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::default()).unwrap();
            preview.seek(0.5).unwrap();
            assert_eq!(
                roughness(preview.world(), id, true),
                if overridden { 0.75 } else { 0.625 }
            );
            preview.seek(0.25).unwrap();
        }
        assert_eq!(roughness(&world, id, true), if overridden { 0.5 } else { 0.25 });
        let overrides = world.get_resource::<AuthoredMaterialOverrideStore>().unwrap();
        let set = overrides.get(id).unwrap();
        assert_eq!(
            set.uniform_words(material_property_key("roughness"), Kind::Float)
                .is_some(),
            overridden
        );
        let (other_words, other_count) = set.uniform_words(material_property_key("other"), Kind::Float).unwrap();
        assert_eq!(&other_words[..other_count], &[0.125f32.to_bits()]);
    }
}

#[test]
fn backward_seek_restores_override_state_captured_at_activation() {
    let mut world = World::new();
    let (_, id) = scene::install(&mut world);
    let handle = acacia_tween::engine::clip_play(
        &scalar(id, "roughness", 1.)
            .with(TweenSettings {
                delay: 1.,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    set_override(&mut world, id, "roughness", 0.5);
    acacia_tween::engine::handle_seek(&handle, &mut world, 1.5).unwrap();
    assert_eq!(roughness(&world, id, true), 0.75);
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.).unwrap();
    assert_eq!(roughness(&world, id, true), 0.5);
    assert!(
        world
            .get_resource::<AuthoredMaterialOverrideStore>()
            .unwrap()
            .get(id)
            .unwrap()
            .uniform_words(material_property_key("roughness"), Kind::Float)
            .is_some()
    );
}

#[test]
fn material_targets_replace_by_field_and_symbolic_definitions_are_reusable() {
    for authored in [false, true] {
        let mut world = World::new();
        let (builtin, project) = scene::install(&mut world);
        let id = if authored { project } else { builtin };
        let first = acacia_tween::engine::clip_play(&scalar(id, "roughness", 1.), &mut world).unwrap();
        tick(&mut world, 0.25);
        let named = TweenTarget::<f32>::named("surface").unwrap();
        let clip = TweenClip::to(named.clone(), 0., 1., Default::default()).unwrap();
        let json = acacia_tween::engine::clip_serialize(&clip).unwrap();
        let clip = acacia_tween::engine::clip_deserialize(&json).unwrap();
        let mut bindings = TweenBindings::default();
        bindings
            .bind_target("surface", TweenTarget::material_float(id, "roughness").unwrap())
            .unwrap();
        let second = acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap();
        tick(&mut world, 0.25);
        assert_eq!(reported_outcome(&mut world, &first), TweenOutcome::Replaced);
        assert!(acacia_tween::engine::handle_is_active(&second, &world));
    }
}

#[test]
fn pbr_extension_animation_updates_render_routing_and_preview_restores_it() {
    use acacia_material::material::{MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_TRANSMISSION};
    let mut world = World::new();
    let (id, _) = scene::install(&mut world);
    let clip = scalar(id, "clearcoat", 1.)
        .join(scalar(id, "transmission", 1.))
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::default()).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(
            preview
                .world()
                .get_resource::<MaterialStore>()
                .unwrap()
                .get::<PbrMaterial>(id)
                .unwrap()
                .lobe_flags(),
            MATERIAL_FLAG_CLEARCOAT | MATERIAL_FLAG_TRANSMISSION
        );
    }
    assert_eq!(
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<PbrMaterial>(id)
            .unwrap()
            .lobe_flags(),
        0
    );
}

#[test]
fn material_sampling_first_write_clear_and_completion_allocate_nothing() {
    let mut world = World::new();
    let (builtin, project) = scene::install(&mut world);
    let handle = acacia_tween::engine::clip_play(
        &scalar(builtin, "roughness", 1.)
            .join(scalar(project, "roughness", 1.))
            .unwrap()
            .join(color(project, "tint", Vec4::ZERO))
            .unwrap(),
        &mut world,
    )
    .unwrap();
    let signature = world
        .get_resource::<AuthoredMaterialStore>()
        .unwrap()
        .get(project)
        .unwrap()
        .binding_signature();
    let (_, allocations) = allocations_during(|| {
        for i in 0..128 {
            if i == 64 {
                world
                    .get_resource_mut::<AuthoredMaterialOverrideStore>()
                    .unwrap()
                    .clear(project, signature)
                    .unwrap();
            }
            tick(&mut world, 1. / 128.);
        }
    });
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(allocations, 0);
}

#[test]
fn clearing_overrides_before_replay_captures_authored_values_without_waiting_for_render() {
    let mut world = World::new();
    let (_, id) = scene::install(&mut world);
    acacia_tween::engine::clip_play(&scalar(id, "roughness", 1.), &mut world).unwrap();
    tick(&mut world, 1.);
    let signature = world
        .get_resource::<AuthoredMaterialStore>()
        .unwrap()
        .get(id)
        .unwrap()
        .binding_signature();
    world
        .get_resource_mut::<AuthoredMaterialOverrideStore>()
        .unwrap()
        .clear(id, signature)
        .unwrap();
    acacia_tween::engine::clip_play(&scalar(id, "roughness", 1.), &mut world).unwrap();
    tick(&mut world, 0.5);
    assert_eq!(roughness(&world, id, true), 0.625);
}

#[test]
fn replaced_override_resources_invalidate_prepared_targets_and_malformed_layouts_are_rejected() {
    let mut world = World::new();
    let (_, id) = scene::install(&mut world);
    let handle = acacia_tween::engine::clip_play(&scalar(id, "roughness", 1.), &mut world).unwrap();
    acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
    world.insert_resource(AuthoredMaterialOverrideStore::new());
    tick(&mut world, 0.1);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);
    let mut store = world.get_resource_mut::<AuthoredMaterialStore>().unwrap();
    let asset = store.get_mut(id).unwrap();
    std::sync::Arc::make_mut(&mut asset.shader)
        .properties
        .push(acacia_render::material::MaterialProperty::uniform(
            "overlap",
            Kind::Float,
            0,
            acacia_value::Value::from_f32(0.),
        ));
    assert_eq!(
        acacia_tween::engine::clip_play(&scalar(id, "roughness", 1.), &mut world).unwrap_err(),
        TweenError::InvalidComposition
    );
    assert!(
        world
            .get_resource::<AuthoredMaterialOverrideStore>()
            .unwrap()
            .get(id)
            .is_none()
    );
}

#[test]
fn unlit_lit_and_stylized_fields_work_and_alpha_mode_changes_invalidate_cutoff_targets() {
    use acacia_material::{AlphaMode, LitMaterial, StylizedMaterial, UnlitMaterial};
    let mut world = World::new();
    let (id, _) = scene::install(&mut world);
    world
        .get_resource_mut::<MaterialStore>()
        .unwrap()
        .insert(id, UnlitMaterial::default().with_uv_rotation(0.));
    acacia_tween::engine::clip_play(&scalar(id, "uv_rotation", 2.), &mut world).unwrap();
    tick(&mut world, 1.);
    assert_eq!(
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<UnlitMaterial>(id)
            .unwrap()
            .uv_rotation(),
        2.
    );
    world
        .get_resource_mut::<MaterialStore>()
        .unwrap()
        .insert(id, LitMaterial::default().with_shininess(0.));
    acacia_tween::engine::clip_play(&scalar(id, "shininess", 32.), &mut world).unwrap();
    tick(&mut world, 1.);
    assert_eq!(
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<LitMaterial>(id)
            .unwrap()
            .shininess(),
        32.
    );
    world
        .get_resource_mut::<MaterialStore>()
        .unwrap()
        .insert(id, StylizedMaterial::default().with_alpha_mode(AlphaMode::Cutoff(0.25)));
    acacia_tween::engine::clip_play(
        &color(id, "rim_color", Vec4::ZERO)
            .join(scalar(id, "rim_strength", 1.))
            .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 1.);
    assert_eq!(
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<StylizedMaterial>(id)
            .unwrap()
            .rim_color(),
        acacia_core::Color::CLEAR
    );
    let handle = acacia_tween::engine::clip_play(&scalar(id, "alpha_cutoff", 1.), &mut world).unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<StylizedMaterial>(id)
            .unwrap()
            .alpha_mode(),
        AlphaMode::Cutoff(0.625)
    );
    world
        .get_resource_mut::<MaterialStore>()
        .unwrap()
        .get_mut::<StylizedMaterial>(id)
        .unwrap()
        .set_alpha_mode(AlphaMode::Blend);
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);
    assert_eq!(
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<StylizedMaterial>(id)
            .unwrap()
            .alpha_mode(),
        AlphaMode::Blend
    );
}

#[test]
fn one_shot_sequence_prepares_authored_material_override_store() {
    let mut world = World::new();
    let (_, id) = scene::install(&mut world);
    let handle = WorldTween::sequence(&mut world)
        .unwrap()
        .append(
            TweenTarget::material_float(id, "roughness").unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap()
        .play()
        .unwrap();
    assert!(
        world
            .get_resource::<AuthoredMaterialOverrideStore>()
            .unwrap()
            .get(id)
            .is_none()
    );
    tick(&mut world, 0.5);
    assert_eq!(roughness(&world, id, true), 0.625);
    world.insert_resource(AuthoredMaterialOverrideStore::new());
    tick(&mut world, 0.1);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);
}
