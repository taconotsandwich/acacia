use acacia_core::engine::{TextureRefParts, asset_id_as_bytes, texture_ref_from_parts};
use acacia_core::{AssetId, MaterialPipelineKind};
use acacia_ffi_abi::out_value;
use acacia_render3d::MaterialPropertyKey;
use acacia_render3d::engine::{
    MAX_MATERIAL_OVERRIDES, MaterialOverridesState, bind_material_overrides, material_property_key_bits,
};
use acacia_render3d::{lit_material_keys, pbr_material_keys};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred};

use super::*;
use crate::material_scene as scene;
use crate::mesh_renderer::{
    FfiBillboardRenderer, FfiDecal, FfiMeshRenderer, acacia_billboard_renderer_set, acacia_decal_set,
    acacia_mesh_renderer_set,
};

mod project;

const FLOAT: u8 = MaterialPropertyKind::Float as u8;
const COLOR: u8 = MaterialPropertyKind::Color as u8;

fn key(name: &str) -> u64 {
    material_property_key_bits(MaterialPropertyKey::new(name))
}

fn world() -> World {
    let mut world = World::new();
    scene::install(&mut world);
    world
}

/// Run `test` on the entity of a mesh renderer that draws `material`.
fn with_mesh(material: MaterialId, test: impl FnOnce(FfiEntity)) {
    crate::register();
    let mut world = world();
    let entity = FfiEntity::from(scene::spawn(&mut world, material));
    enter_world(&mut world, |_| test(entity)).expect("no world is bound");
}

fn set(entity: FfiEntity, key: u64, kind: u8, words: &[u32]) -> StatusCode {
    // SAFETY: `words` is a live slice of `words.len()` values.
    unsafe { acacia_material_overrides_set_uniform(entity, key, kind, words.as_ptr(), words.len()) }
}

fn set_float(entity: FfiEntity, name: &str, value: f32) -> StatusCode {
    set(entity, key(name), FLOAT, &[value.to_bits()])
}

/// The float override of `name`, when one is set.
fn float(entity: FfiEntity, name: &str) -> Result<Option<f32>, StatusCode> {
    let mut words = [0u32; 1];
    let (status, present) = out_value(|present| {
        // SAFETY: `words` is a live, unaliased buffer of one value.
        unsafe { acacia_material_overrides_get_uniform(entity, key(name), FLOAT, words.as_mut_ptr(), 1, present) }
    });
    match (status, present) {
        (StatusCode::Ok, 0) => Ok(None),
        (StatusCode::Ok, _) => Ok(Some(f32::from_bits(words[0]))),
        (status, _) => Err(status),
    }
}

fn mesh_data(material: MaterialId) -> FfiMeshRenderer {
    FfiMeshRenderer {
        material: *asset_id_as_bytes(&material.0),
        sort_order: 0,
        sort_layer: 0,
        shadow_casting_mode: crate::mesh_renderer::FfiShadowCastingMode::ON,
        receive_shadows: 1,
        lightmap_scale: 1.0,
        global_illumination: crate::mesh_renderer::FfiGlobalIllumination::PROBE_VOLUMES,
    }
}

#[test]
fn a_uniform_override_reads_back_until_it_is_cleared() {
    with_mesh(scene::project(), |entity| {
        assert_eq!(float(entity, "roughness"), Ok(None));
        assert_eq!(set_float(entity, "roughness", 0.625), StatusCode::Ok);
        let tint = [0.1f32, 0.2, 0.3, 0.4].map(f32::to_bits);
        assert_eq!(set(entity, key("tint"), COLOR, &tint), StatusCode::Ok);

        assert_eq!(float(entity, "roughness"), Ok(Some(0.625)));
        let mut words = [0; 4];
        let (status, present) = out_value(|present| {
            // SAFETY: `words` is a live, unaliased buffer of four values.
            unsafe { acacia_material_overrides_get_uniform(entity, key("tint"), COLOR, words.as_mut_ptr(), 4, present) }
        });
        assert_eq!((status, present, words), (StatusCode::Ok, 1, tint));

        assert_eq!(
            acacia_material_overrides_clear(entity, key("roughness")),
            StatusCode::Ok
        );
        assert_eq!(float(entity, "roughness"), Ok(None));
        assert_eq!(
            acacia_material_overrides_clear(entity, key("roughness")),
            StatusCode::Ok
        );
        assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::Ok);
        assert_eq!(acacia_material_overrides_clear_all(entity), StatusCode::Ok);
        assert_eq!(float(entity, "roughness"), Ok(None));
    });
}

#[test]
fn a_texture_override_reads_back_every_kind_and_refuses_the_empty_one() {
    with_mesh(scene::builtin(), |entity| {
        let slot = material_property_key_bits(pbr_material_keys::NORMAL_TEXTURE);
        let read = || {
            let mut texture = FfiTextureRef::from(TextureRef::nil());
            let (status, present) = out_value(|present| {
                acacia_material_overrides_get_texture(entity, slot, Out::from(&mut texture), present)
            });
            assert_eq!(status, StatusCode::Ok);
            (present, texture_ref("texture", Some(&texture)).unwrap())
        };
        assert_eq!(read(), (0, TextureRef::nil()));
        for parts in [
            TextureRefParts::Texture(AssetId::new()),
            TextureRefParts::RenderTexture(AssetId::new()),
            TextureRefParts::RuntimeTexture(7),
            TextureRefParts::RuntimeRenderTexture(9),
        ] {
            let texture = texture_ref_from_parts(parts);
            let ffi = FfiTextureRef::from(texture);
            assert_eq!(
                acacia_material_overrides_set_texture(entity, slot, Some(&ffi)),
                StatusCode::Ok
            );
            assert_eq!(read(), (1, texture));
        }

        let empty = FfiTextureRef::from(TextureRef::nil());
        assert_eq!(
            acacia_material_overrides_set_texture(entity, slot, Some(&empty)),
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().contains("is nil"), "{}", peek_last_error());
        let stale = FfiTextureRef {
            handle: 0,
            ..FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(7)))
        };
        assert_eq!(
            acacia_material_overrides_set_texture(entity, slot, Some(&stale)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "texture: a runtime or render texture needs a non-zero handle"
        );
        assert_eq!(read().0, 1);
    });
}

#[test]
fn a_refused_write_names_its_reason_and_changes_nothing() {
    with_mesh(scene::project(), |entity| {
        assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::Ok);
        let cases: [(&str, u8, &[u32], &str); 6] = [
            ("missing", FLOAT, &[0], "has no property"),
            ("tint", FLOAT, &[0], "is not of the kind"),
            ("roughness", FLOAT, &[f32::NAN.to_bits()], "NaN or infinite"),
            ("roughness", FLOAT, &[0, 0], "word_count"),
            (
                "roughness",
                MaterialPropertyKind::Texture as u8,
                &[],
                "kind: not a uniform",
            ),
            ("roughness", 200, &[0], "kind: not a uniform"),
        ];
        for (name, kind, words, reason) in cases {
            assert_eq!(
                set(entity, key(name), kind, words),
                StatusCode::InvalidArgument,
                "{reason}"
            );
            assert!(peek_last_error().contains(reason), "{reason}: {}", peek_last_error());
        }
        let bool_kind = MaterialPropertyKind::Bool as u8;
        assert_eq!(
            set(entity, key("roughness"), bool_kind, &[2]),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "words: a bool is 0 or 1");
        assert_eq!(float(entity, "roughness"), Ok(Some(0.5)));
        assert_eq!(float(entity, "missing"), Err(StatusCode::InvalidArgument));
    });
}

#[test]
fn null_buffers_name_their_parameter() {
    with_mesh(scene::project(), |entity| {
        let roughness = key("roughness");
        let mut word = 0u32;
        let mut present = 0u8;
        let mut texture = FfiTextureRef::from(TextureRef::nil());
        // SAFETY: a null pointer is refused before anything is read.
        let status = unsafe { acacia_material_overrides_set_uniform(entity, roughness, FLOAT, std::ptr::null(), 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(peek_last_error().starts_with("words: null pointer"));
        // SAFETY: a null pointer is refused before anything is written.
        let status = unsafe {
            acacia_material_overrides_get_uniform(
                entity,
                roughness,
                FLOAT,
                std::ptr::null_mut(),
                1,
                Out::from(&mut present),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(peek_last_error().starts_with("out_words: null pointer"));
        // SAFETY: `word` is one live, unaliased value.
        let status =
            unsafe { acacia_material_overrides_get_uniform(entity, roughness, FLOAT, &mut word, 1, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_present: null pointer");
        assert_eq!(
            acacia_material_overrides_set_texture(entity, roughness, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "texture: null pointer");
        let status = acacia_material_overrides_get_texture(entity, roughness, Out::null(), Out::from(&mut present));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_texture: null pointer");
        let status = acacia_material_overrides_get_texture(entity, roughness, Out::from(&mut texture), Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_present: null pointer");
    });
}

#[test]
fn an_entity_without_exactly_one_renderer_or_a_dead_one_is_refused() {
    crate::register();
    let mut world = world();
    let bare = world.spawn();
    let both = scene::spawn(&mut world, scene::project());
    world.insert(both, Decal::default());
    let dead = scene::spawn(&mut world, scene::project());
    world.despawn(dead);
    enter_world(&mut world, |_| {
        for (entity, status) in [
            (bare, StatusCode::ComponentNotFound),
            (both, StatusCode::InvalidArgument),
            (dead, StatusCode::EntityDead),
        ] {
            let entity = FfiEntity::from(entity);
            assert_eq!(set_float(entity, "roughness", 0.5), status);
            assert_eq!(float(entity, "roughness"), Err(status));
            assert_eq!(acacia_material_overrides_clear(entity, key("roughness")), status);
            assert_eq!(acacia_material_overrides_clear_all(entity), status);
        }
    })
    .expect("no world is bound");
}

#[test]
fn a_world_without_layouts_is_an_internal_error() {
    crate::register();
    let mut world = world();
    let entity = FfiEntity::from(scene::spawn(&mut world, scene::project()));
    world.remove_resource::<MaterialBindingLayouts>();
    enter_world(&mut world, |_| {
        assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::InternalError);
    })
    .expect("no world is bound");
}

#[test]
fn the_entry_cap_refuses_one_more_key() {
    let unloaded = MaterialId(AssetId::new());
    with_mesh(unloaded, |entity| {
        for index in 0..MAX_MATERIAL_OVERRIDES {
            assert_eq!(set_float(entity, &format!("held{index}"), 0.5), StatusCode::Ok);
        }
        assert_eq!(set_float(entity, "one_more", 0.5), StatusCode::InvalidArgument);
        assert!(peek_last_error().contains("already holds"), "{}", peek_last_error());
        assert_eq!(set_float(entity, "held0", 0.75), StatusCode::Ok);
        assert_eq!(float(entity, "held0"), Ok(Some(0.75)));
    });
}

/// Run `script` as one deferred dispatch on `entity`, then apply what it
/// queued and return the entries `entity` ends up with.
fn dispatch(entity: Entity, world: &mut World, script: impl FnOnce(FfiEntity)) -> Vec<MaterialOverrideValue> {
    crate::register();
    enter_world(world, |scope| {
        enter_deferred();
        begin_script_overlay();
        script(FfiEntity::from(entity));
        end_script_overlay();
        exit_deferred();
        scope.with_mut(|world| {
            assert_eq!(
                acacia_scripting_core::script_commands::flush_core_commands(world),
                StatusCode::Ok
            );
            acacia_scripting_ffi::domain_commands::flush_domain_commands(world);
        });
    })
    .expect("no world is bound");
    let overrides = world.get_component::<MaterialOverrides>(entity).unwrap();
    MaterialOverridesState::of(&overrides)
        .entries()
        .iter()
        .map(|entry| entry.value())
        .collect()
}

fn uniform(kind: MaterialPropertyKind, values: &[f32]) -> MaterialOverrideValue {
    MaterialOverrideValue::Uniform {
        kind,
        words: scene::words(values),
    }
}

#[test]
fn deferred_writes_read_back_at_once_and_land_after_the_dispatch() {
    let mut world = world();
    let entity = scene::spawn(&mut world, scene::project());
    let landed = dispatch(entity, &mut world, |entity| {
        assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::Ok);
        assert_eq!(set_float(entity, "other", 0.25), StatusCode::Ok);
        assert_eq!(float(entity, "roughness"), Ok(Some(0.5)));
        assert_eq!(
            set_float(entity, "roughness", f32::INFINITY),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_material_overrides_clear(entity, key("other")), StatusCode::Ok);
        assert_eq!(float(entity, "other"), Ok(None));
    });
    assert_eq!(landed, [uniform(MaterialPropertyKind::Float, &[0.5])]);
    let landed = dispatch(entity, &mut world, |entity| {
        assert_eq!(acacia_material_overrides_clear_all(entity), StatusCode::Ok);
        assert_eq!(float(entity, "roughness"), Ok(None));
    });
    assert_eq!(landed, []);
}

#[test]
fn a_write_is_checked_against_the_material_assigned_in_the_same_dispatch() {
    let mut world = world();
    let entity = scene::spawn(&mut world, scene::project());
    let tint = [0.1f32, 0.2, 0.3, 0.4].map(f32::to_bits);
    let landed = dispatch(entity, &mut world, |entity| {
        let data = mesh_data(scene::builtin());
        assert_eq!(acacia_mesh_renderer_set(entity, Some(&data)), StatusCode::Ok);
        assert_eq!(set(entity, key("tint"), COLOR, &tint), StatusCode::InvalidArgument);
        assert_eq!(set(entity, key("base_color"), COLOR, &tint), StatusCode::Ok);
    });
    assert_eq!(landed, [uniform(MaterialPropertyKind::Color, &[0.1, 0.2, 0.3, 0.4])]);
}

/// The keys `entity` holds.
fn held_keys(world: &World, entity: Entity) -> Vec<MaterialPropertyKey> {
    let overrides = world.get_component::<MaterialOverrides>(entity).unwrap();
    MaterialOverridesState::of(&overrides)
        .entries()
        .iter()
        .map(|entry| entry.key())
        .collect()
}

#[test]
fn a_write_for_an_unloaded_material_assigned_in_the_same_dispatch_waits_for_it() {
    for emptied in [false, true] {
        let mut world = world();
        let entity = scene::spawn(&mut world, scene::project());
        dispatch(entity, &mut world, |entity| {
            assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::Ok);
        });
        bind_material_overrides(&mut world);

        let unloaded = MaterialId(AssetId::new());
        dispatch(entity, &mut world, |entity| {
            if emptied {
                assert_eq!(
                    acacia_material_overrides_clear(entity, key("roughness")),
                    StatusCode::Ok
                );
            }
            let data = mesh_data(unloaded);
            assert_eq!(acacia_mesh_renderer_set(entity, Some(&data)), StatusCode::Ok);
            assert_eq!(set_float(entity, "shininess", 8.0), StatusCode::Ok);
            assert_eq!(set_float(entity, "missing", 1.0), StatusCode::Ok);
            assert_eq!(float(entity, "shininess"), Ok(Some(8.0)));
        });
        bind_material_overrides(&mut world);
        world
            .resource_mut::<MaterialBindingLayouts>()
            .publish_builtin(unloaded, MaterialPipelineKind::Lit, |_, _| [0; 4]);
        bind_material_overrides(&mut world);
        assert_eq!(
            held_keys(&world, entity),
            [lit_material_keys::SHININESS],
            "emptied: {emptied}"
        );
    }
}

#[test]
fn a_renderer_added_in_the_same_dispatch_takes_overrides() {
    let material = *asset_id_as_bytes(&scene::builtin().0);
    let add: [fn([u8; 16], FfiEntity) -> StatusCode; 3] = [
        |material, entity| {
            let data = mesh_data(MaterialId(asset_id_from_bytes(material)));
            acacia_mesh_renderer_set(entity, Some(&data))
        },
        |material, entity| {
            let data = FfiBillboardRenderer {
                material,
                size_x: 1.0,
                size_y: 1.0,
                sort_order: 0,
                sort_layer: 0,
            };
            acacia_billboard_renderer_set(entity, Some(&data))
        },
        |material, entity| {
            let data = FfiDecal {
                material,
                priority: 0,
                layer_mask: 1,
                channels: 1,
            };
            acacia_decal_set(entity, Some(&data))
        },
    ];
    for add in add {
        let mut world = world();
        let entity = world.spawn();
        let landed = dispatch(entity, &mut world, |entity| {
            assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::ComponentNotFound);
            assert_eq!(add(material, entity), StatusCode::Ok);
            assert_eq!(float(entity, "roughness"), Ok(None));
            assert_eq!(set_float(entity, "roughness", 0.5), StatusCode::Ok);
            assert_eq!(set_float(entity, "metallic", 0.75), StatusCode::Ok);
            assert_eq!(float(entity, "roughness"), Ok(Some(0.5)));
        });
        assert_eq!(
            landed,
            [0.5, 0.75].map(|value| uniform(MaterialPropertyKind::Float, &[value]))
        );
    }
}
