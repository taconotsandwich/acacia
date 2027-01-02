#![cfg(feature = "material")]
#[path = "support/outcomes.rs"]
mod outcomes;
use outcomes::reported_outcome;
#[path = "../../acacia-rendering3d-ffi/src/tween_test_fixtures/material_scene.rs"]
mod scene;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_core::{AssetId, Color, Entity, MaterialPipelineKind, Vector4};
use acacia_ecs::World;
use acacia_render::material::{MaterialBindingLayout, MaterialPropertyKind as Kind, PROJECT_MATERIAL_BINDING_DOMAIN};
use acacia_render3d::engine::{self, MaterialBindingLayouts, MaterialOverrideValue, MaterialOverridesState};
use acacia_render3d::{
    MaterialId, MaterialOverrides, MaterialPropertyKey, MeshRenderer, lit_material_keys, pbr_material_keys,
    stylized_material_keys, unlit_material_keys,
};
use acacia_tween::engine::WorldTween;
use acacia_tween::{
    TweenBindings, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenPreview, TweenSettings,
    TweenTarget, TweenUpdatePhase, runtime,
};
#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}
fn key(name: &str) -> MaterialPropertyKey {
    MaterialPropertyKey::new(name)
}
fn scalar_key(entity: Entity, key: MaterialPropertyKey, value: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::material_float(entity, key).unwrap(),
        value,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn scalar(entity: Entity, name: &str, value: f32) -> TweenClip {
    scalar_key(entity, key(name), value)
}
fn color_key(entity: Entity, key: MaterialPropertyKey, value: Vector4) -> TweenClip {
    TweenClip::to(
        TweenTarget::material_color(entity, key).unwrap(),
        value,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn color(entity: Entity, name: &str, value: Vector4) -> TweenClip {
    color_key(entity, key(name), value)
}
/// The words of the override `entity` holds for `key`, if any.
fn override_words(world: &World, entity: Entity, key: MaterialPropertyKey) -> Option<[u32; 4]> {
    let overrides = world.get_component::<MaterialOverrides>(entity)?;
    match MaterialOverridesState::of(&overrides).value(key)? {
        MaterialOverrideValue::Uniform { words, .. } => Some(words),
        MaterialOverrideValue::Texture(_) => None,
    }
}
fn override_float(world: &World, entity: Entity, name: &str) -> Option<f32> {
    override_words(world, entity, key(name)).map(|words| f32::from_bits(words[0]))
}
/// The value `entity` draws for the float `name`: its override, else its
/// material's own value.
fn drawn(world: &World, entity: Entity, name: &str) -> f32 {
    override_float(world, entity, name).unwrap_or_else(|| {
        let material = engine::world_renderer_material(world, entity).unwrap();
        let words = world
            .resource::<MaterialBindingLayouts>()
            .material_value(material, key(name))
            .unwrap();
        f32::from_bits(words[0])
    })
}
fn set_override(world: &mut World, entity: Entity, name: &str, value: f32) {
    let material = engine::world_renderer_material(world, entity).unwrap();
    let check = engine::property_check(
        &world.resource::<MaterialBindingLayouts>(),
        material,
        key(name),
        Kind::Float,
    )
    .unwrap();
    let mut overrides = world.get_component_mut::<MaterialOverrides>(entity).unwrap();
    let write = engine::check_set_uniform(&overrides, check, key(name), Kind::Float, scene::words(&[value])).unwrap();
    engine::apply_set(&mut overrides, write);
}
fn clear_all(world: &mut World, entity: Entity) {
    engine::apply_clear_all(&mut world.get_component_mut::<MaterialOverrides>(entity).unwrap());
}
fn entry_count(world: &World, entity: Entity) -> usize {
    MaterialOverridesState::of(&world.get_component::<MaterialOverrides>(entity).unwrap())
        .entries()
        .len()
}
/// How many entries `entity` draws over the material it names.
fn drawn_entry_count(world: &World, entity: Entity) -> usize {
    let material = engine::world_renderer_material(world, entity).unwrap();
    let layouts = world.resource::<MaterialBindingLayouts>();
    let signature = layouts.layout(material).unwrap().signature();
    MaterialOverridesState::of(&world.get_component::<MaterialOverrides>(entity).unwrap())
        .drawn_entries(signature)
        .len()
}
fn point_at(world: &mut World, entity: Entity, material: MaterialId) {
    world
        .get_component_mut::<MeshRenderer>(entity)
        .unwrap()
        .set_material(material.into());
}
/// A world with both scene materials and one renderer drawing each.
fn renderers(world: &mut World) -> (Entity, Entity) {
    scene::install(world);
    (
        scene::spawn(world, scene::builtin()),
        scene::spawn(world, scene::project()),
    )
}

#[test]
fn sequences_capture_on_activation_and_write_actual_material_values() {
    for authored in [false, true] {
        for small in [false, true] {
            let mut world = World::new();
            let (builtin, project) = renderers(&mut world);
            let entity = if authored { project } else { builtin };
            let initial = drawn(&world, entity, "roughness");
            let handle = acacia_tween::engine::clip_play(
                &scalar(entity, "roughness", 1.)
                    .append(scalar(entity, "roughness", 0.))
                    .unwrap(),
                &mut world,
            )
            .unwrap();
            assert_eq!(drawn(&world, entity, "roughness"), initial);
            assert_eq!(override_float(&world, entity, "roughness"), None);
            if small {
                for _ in 0..6 {
                    tick(&mut world, 0.25);
                }
            } else {
                tick(&mut world, 1.5);
            }
            assert_eq!(drawn(&world, entity, "roughness"), 0.5);
            tick(&mut world, 0.5);
            assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
            assert_eq!(override_float(&world, entity, "roughness"), Some(0.));
        }
    }
}

#[test]
fn rgba_and_rgb_have_explicit_alpha_semantics_and_type_validation() {
    let mut world = World::new();
    let (builtin, project) = renderers(&mut world);
    for (entity, rgba, rgb) in [
        (
            builtin,
            pbr_material_keys::BASE_COLOR,
            pbr_material_keys::EMISSIVE_COLOR,
        ),
        (project, key("tint"), key("glow")),
    ] {
        assert_eq!(
            acacia_tween::engine::clip_play(&scalar_key(entity, rgba, 1.), &mut world).unwrap_err(),
            TweenError::TypeMismatch
        );
        assert_eq!(
            acacia_tween::engine::clip_play(&color(entity, "roughness", Vector4::ONE), &mut world).unwrap_err(),
            TweenError::TypeMismatch
        );
        assert_eq!(
            acacia_tween::engine::clip_play(&color_key(entity, rgb, Vector4::ZERO), &mut world).unwrap_err(),
            TweenError::InvalidValue
        );
        acacia_tween::engine::clip_play(
            &color_key(entity, rgba, Vector4::ZERO)
                .join(color_key(entity, rgb, Vector4::ONE))
                .unwrap(),
            &mut world,
        )
        .unwrap();
    }
    tick(&mut world, 0.5);
    let half = 0.5f32.to_bits();
    for (entity, rgba, rgb) in [
        (
            builtin,
            pbr_material_keys::BASE_COLOR,
            pbr_material_keys::EMISSIVE_COLOR,
        ),
        (project, key("tint"), key("glow")),
    ] {
        assert_eq!(override_words(&world, entity, rgba), Some([half; 4]));
        assert_eq!(override_words(&world, entity, rgb), Some([half, half, half, 0]));
    }
}

#[test]
fn a_color_tween_refuses_to_start_from_an_hdr_value() {
    let mut world = World::new();
    let (entity, _) = renderers(&mut world);
    let emissive = pbr_material_keys::EMISSIVE_COLOR;
    let to_white = TweenClip::to(
        TweenTarget::material_color(entity, emissive).unwrap(),
        Color::WHITE,
        1.,
        Default::default(),
    )
    .unwrap();
    let hdr = color_key(entity, emissive, Vector4::new(4., 6., 8., 1.));
    acacia_tween::engine::clip_play(&hdr, &mut world).unwrap();
    tick(&mut world, 1.);
    let lit = override_words(&world, entity, emissive);
    assert_eq!(lit, Some([4f32, 6., 8., 0.].map(f32::to_bits)));
    assert!(acacia_tween::engine::clip_play(&to_white, &mut world).is_err());
    tick(&mut world, 1.);
    assert_eq!(override_words(&world, entity, emissive), lit);
}

#[test]
fn removal_replacement_and_hot_reload_reap_paused_delayed_and_forced_playback() {
    for authored in [false, true] {
        for change in 0..4 {
            for mode in 0..3 {
                for complete in [false, true] {
                    let mut world = World::new();
                    let (builtin, project) = renderers(&mut world);
                    let entity = if authored { project } else { builtin };
                    let handle = acacia_tween::engine::clip_play(
                        &scalar(entity, "roughness", 1.)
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
                    let material = if authored { scene::project() } else { scene::builtin() };
                    let outcome = match change {
                        0 => {
                            world.remove_component::<MeshRenderer>(entity);
                            TweenOutcome::TargetDestroyed
                        }
                        1 => {
                            world.despawn(entity);
                            TweenOutcome::TargetDestroyed
                        }
                        2 => {
                            let other = if authored { scene::builtin() } else { scene::project() };
                            point_at(&mut world, entity, other);
                            TweenOutcome::BindingInvalidated
                        }
                        _ => {
                            world
                                .resource_mut::<MaterialBindingLayouts>()
                                .retain(|kept| kept != material);
                            TweenOutcome::BindingInvalidated
                        }
                    };
                    if complete {
                        acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
                    } else {
                        tick(&mut world, 0.1);
                    }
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
        let (_, entity) = renderers(&mut world);
        set_override(&mut world, entity, "other", 0.125);
        if overridden {
            set_override(&mut world, entity, "roughness", 0.5);
        }
        let clip = scalar(entity, "roughness", 1.);
        {
            let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::default()).unwrap();
            preview.seek(0.5).unwrap();
            assert_eq!(
                drawn(preview.world(), entity, "roughness"),
                if overridden { 0.75 } else { 0.625 }
            );
            preview.seek(0.25).unwrap();
        }
        assert_eq!(drawn(&world, entity, "roughness"), if overridden { 0.5 } else { 0.25 });
        assert_eq!(override_float(&world, entity, "roughness").is_some(), overridden);
        assert_eq!(override_float(&world, entity, "other"), Some(0.125));
    }
}

#[test]
fn restoring_a_baseline_without_an_override_clears_only_that_key_of_that_entity() {
    let mut world = World::new();
    scene::install(&mut world);
    let entity = scene::spawn(&mut world, scene::project());
    let sibling = scene::spawn(&mut world, scene::project());
    set_override(&mut world, entity, "other", 0.125);
    set_override(&mut world, sibling, "roughness", 0.5);
    let clip = scalar(entity, "roughness", 1.)
        .join(scalar(entity, "other", 1.))
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::default()).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(override_float(preview.world(), entity, "roughness"), Some(0.625));
        assert_eq!(override_float(preview.world(), entity, "other"), Some(0.5625));
    }
    assert_eq!(override_float(&world, entity, "roughness"), None);
    assert_eq!(override_float(&world, entity, "other"), Some(0.125));
    assert_eq!(override_float(&world, sibling, "roughness"), Some(0.5));
    assert_eq!(entry_count(&world, sibling), 1);
}

#[test]
fn entities_sharing_a_material_tween_independently() {
    let mut world = World::new();
    scene::install(&mut world);
    let first = scene::spawn(&mut world, scene::project());
    let second = scene::spawn(&mut world, scene::project());
    let up = acacia_tween::engine::clip_play(&scalar(first, "roughness", 1.), &mut world).unwrap();
    let down = acacia_tween::engine::clip_play(&scalar(second, "roughness", 0.), &mut world).unwrap();
    tick(&mut world, 0.5);
    assert!(acacia_tween::engine::handle_is_active(&up, &world));
    assert!(acacia_tween::engine::handle_is_active(&down, &world));
    assert_eq!(override_float(&world, first, "roughness"), Some(0.625));
    assert_eq!(override_float(&world, second, "roughness"), Some(0.125));
    assert_eq!(
        world
            .resource::<MaterialBindingLayouts>()
            .material_value(scene::project(), key("roughness")),
        Some(scene::words(&[0.25]))
    );
}

#[test]
fn backward_seek_restores_override_state_captured_at_activation() {
    let mut world = World::new();
    let (_, entity) = renderers(&mut world);
    let handle = acacia_tween::engine::clip_play(
        &scalar(entity, "roughness", 1.)
            .with(TweenSettings {
                delay: 1.,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    set_override(&mut world, entity, "roughness", 0.5);
    acacia_tween::engine::handle_seek(&handle, &mut world, 1.5).unwrap();
    assert_eq!(drawn(&world, entity, "roughness"), 0.75);
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.).unwrap();
    assert_eq!(override_float(&world, entity, "roughness"), Some(0.5));
}

#[test]
fn material_targets_replace_by_field_and_symbolic_definitions_are_reusable() {
    for authored in [false, true] {
        let mut world = World::new();
        let (builtin, project) = renderers(&mut world);
        let entity = if authored { project } else { builtin };
        let first = acacia_tween::engine::clip_play(&scalar(entity, "roughness", 1.), &mut world).unwrap();
        tick(&mut world, 0.25);
        let named = TweenTarget::<f32>::named("surface").unwrap();
        let clip = TweenClip::to(named.clone(), 0., 1., Default::default()).unwrap();
        let json = acacia_tween::engine::clip_serialize(&clip).unwrap();
        let clip = acacia_tween::engine::clip_deserialize(&json).unwrap();
        let mut bindings = TweenBindings::default();
        bindings
            .bind_target(
                "surface",
                TweenTarget::material_float(entity, key("roughness")).unwrap(),
            )
            .unwrap();
        let second = acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap();
        tick(&mut world, 0.25);
        assert_eq!(reported_outcome(&mut world, &first), TweenOutcome::Replaced);
        assert!(acacia_tween::engine::handle_is_active(&second, &world));
    }
}

#[test]
fn pbr_lobe_tweens_override_one_entity_and_leave_the_material_alone() {
    let mut world = World::new();
    let (entity, _) = renderers(&mut world);
    let clip = scalar_key(entity, pbr_material_keys::CLEARCOAT, 1.)
        .join(scalar_key(entity, pbr_material_keys::TRANSMISSION, 1.))
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::default()).unwrap();
        preview.seek(0.5).unwrap();
        let half = Some(scene::words(&[0.5]));
        assert_eq!(
            override_words(preview.world(), entity, pbr_material_keys::CLEARCOAT),
            half
        );
        assert_eq!(
            override_words(preview.world(), entity, pbr_material_keys::TRANSMISSION),
            half
        );
        let layouts = preview.world().resource::<MaterialBindingLayouts>();
        for lobe in [pbr_material_keys::CLEARCOAT, pbr_material_keys::TRANSMISSION] {
            assert_eq!(layouts.material_value(scene::builtin(), lobe), Some([0; 4]));
        }
    }
    assert_eq!(entry_count(&world, entity), 0);
}

#[test]
fn material_sampling_first_write_clear_and_completion_allocate_nothing() {
    let mut world = World::new();
    let (builtin, project) = renderers(&mut world);
    let handle = acacia_tween::engine::clip_play(
        &scalar(builtin, "roughness", 1.)
            .join(scalar(project, "roughness", 1.))
            .unwrap()
            .join(color(project, "tint", Vector4::ZERO))
            .unwrap(),
        &mut world,
    )
    .unwrap();
    let (_, allocations) = allocations_during(|| {
        for i in 0..128 {
            if i == 64 {
                clear_all(&mut world, project);
            }
            tick(&mut world, 1. / 128.);
        }
    });
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(allocations, 0);
}

#[test]
fn clearing_overrides_before_replay_captures_material_values() {
    let mut world = World::new();
    let (_, entity) = renderers(&mut world);
    acacia_tween::engine::clip_play(&scalar(entity, "roughness", 1.), &mut world).unwrap();
    tick(&mut world, 1.);
    clear_all(&mut world, entity);
    acacia_tween::engine::clip_play(&scalar(entity, "roughness", 1.), &mut world).unwrap();
    tick(&mut world, 0.5);
    assert_eq!(drawn(&world, entity, "roughness"), 0.625);
}

#[test]
fn a_material_change_invalidates_prepared_targets_and_colliding_keys_are_rejected() {
    let mut world = World::new();
    let (_, entity) = renderers(&mut world);
    let handle = acacia_tween::engine::clip_play(&scalar(entity, "roughness", 1.), &mut world).unwrap();
    acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
    point_at(&mut world, entity, scene::builtin());
    tick(&mut world, 0.1);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);

    let colliding = MaterialId(AssetId::from_stable_name("test://tween-colliding-material"));
    world.resource_mut::<MaterialBindingLayouts>().publish(
        colliding,
        MaterialBindingLayout::from_rows(
            PROJECT_MATERIAL_BINDING_DOMAIN,
            &[("roughness", Kind::Float), ("roughness", Kind::Float)],
        ),
        |_, _| [0; 4],
    );
    let malformed = scene::spawn(&mut world, colliding);
    assert_eq!(
        acacia_tween::engine::clip_play(&scalar(malformed, "roughness", 1.), &mut world).unwrap_err(),
        TweenError::InvalidComposition
    );
    assert_eq!(entry_count(&world, malformed), 0);
}

/// An entity whose set holds `roughness` and one more entry of the material
/// it drew until this frame, and the roughness of the material it draws.
fn switched(world: &mut World, authored: bool) -> (Entity, f32) {
    let (builtin, project) = renderers(world);
    let (entity, other, material, own) = if authored {
        (builtin, "metallic", scene::project(), 0.25)
    } else {
        (project, "other", scene::builtin(), 0.5)
    };
    set_override(world, entity, "roughness", 0.9);
    set_override(world, entity, other, 0.125);
    point_at(world, entity, material);
    (entity, own)
}

#[test]
fn a_tween_started_in_the_frame_of_a_material_switch_starts_from_the_new_material() {
    for authored in [false, true] {
        let mut world = World::new();
        let (entity, own) = switched(&mut world, authored);
        let handle = acacia_tween::engine::clip_play(&scalar(entity, "roughness", 1.), &mut world).unwrap();
        tick(&mut world, 0.5);
        assert_eq!(override_float(&world, entity, "roughness"), Some((own + 1.) / 2.));
        assert_eq!((entry_count(&world, entity), drawn_entry_count(&world, entity)), (1, 1));
        tick(&mut world, 0.5);
        assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
    }
}

#[test]
fn a_preview_opened_in_the_frame_of_a_material_switch_restores_the_new_material() {
    for authored in [false, true] {
        for seek in [false, true] {
            let mut world = World::new();
            let (entity, own) = switched(&mut world, authored);
            let clip = scalar(entity, "roughness", 1.);
            {
                let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::default()).unwrap();
                if seek {
                    preview.seek(0.5).unwrap();
                    assert_eq!(drawn(preview.world(), entity, "roughness"), (own + 1.) / 2.);
                }
            }
            assert_eq!(
                drawn_entry_count(&world, entity),
                0,
                "authored: {authored}, seek: {seek}"
            );
            engine::bind_material_overrides(&mut world);
            assert_eq!(entry_count(&world, entity), 0, "authored: {authored}, seek: {seek}");
            assert_eq!(drawn(&world, entity, "roughness"), own);
        }
    }
}

#[test]
fn unlit_lit_and_stylized_keys_tween_and_alpha_cutoff_writes_only_the_override() {
    let mut world = World::new();
    scene::install(&mut world);
    let mut spawn = |kind, cutoff: f32| {
        let material = MaterialId(AssetId::new());
        world
            .resource_mut::<MaterialBindingLayouts>()
            .publish_builtin(material, kind, |key, _| {
                if key == stylized_material_keys::ALPHA_CUTOFF {
                    scene::words(&[cutoff])
                } else {
                    [0; 4]
                }
            });
        scene::spawn(&mut world, material)
    };
    let unlit = spawn(MaterialPipelineKind::Unlit, 0.);
    let lit = spawn(MaterialPipelineKind::Lit, 0.);
    let stylized = spawn(MaterialPipelineKind::Stylized, 0.25);
    acacia_tween::engine::clip_play(&scalar_key(unlit, unlit_material_keys::UV_ROTATION, 2.), &mut world).unwrap();
    acacia_tween::engine::clip_play(&scalar_key(lit, lit_material_keys::SHININESS, 32.), &mut world).unwrap();
    acacia_tween::engine::clip_play(
        &color_key(stylized, stylized_material_keys::RIM_COLOR, Vector4::ZERO)
            .join(scalar_key(stylized, stylized_material_keys::RIM_STRENGTH, 1.))
            .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 1.);
    assert_eq!(
        override_words(&world, unlit, unlit_material_keys::UV_ROTATION),
        Some(scene::words(&[2.]))
    );
    assert_eq!(
        override_words(&world, lit, lit_material_keys::SHININESS),
        Some(scene::words(&[32.]))
    );
    assert_eq!(
        override_words(&world, stylized, stylized_material_keys::RIM_COLOR),
        Some([0; 4])
    );
    let handle = acacia_tween::engine::clip_play(
        &scalar_key(stylized, stylized_material_keys::ALPHA_CUTOFF, 1.),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        override_words(&world, stylized, stylized_material_keys::ALPHA_CUTOFF),
        Some(scene::words(&[0.625]))
    );
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
    assert_eq!(
        override_words(&world, stylized, stylized_material_keys::ALPHA_CUTOFF),
        Some(scene::words(&[1.]))
    );
}

#[test]
fn one_shot_sequence_reserves_the_entity_set() {
    let mut world = World::new();
    let (_, entity) = renderers(&mut world);
    let handle = WorldTween::sequence(&mut world)
        .unwrap()
        .append(
            TweenTarget::material_float(entity, key("roughness")).unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap()
        .play()
        .unwrap();
    assert_eq!(entry_count(&world, entity), 0);
    tick(&mut world, 0.5);
    assert_eq!(drawn(&world, entity, "roughness"), 0.625);
    point_at(&mut world, entity, scene::builtin());
    tick(&mut world, 0.1);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);
}
