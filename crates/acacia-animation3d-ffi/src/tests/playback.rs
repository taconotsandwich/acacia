use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_animation_core::engine::{
    parameter_layout_bool_names_mut, parameter_layout_float_names_mut, parameter_layout_int_names_mut,
    parameter_layout_vec3_names_mut,
};
use acacia_animation_core::{ParameterLayout, SlotReplacement};
use acacia_animation3d::engine;
use acacia_animation3d::montage::{BlendParams, Montage3D};
use acacia_binary::typed_payload;
use acacia_core::AssetState;
use acacia_core::playback::{PlaybackContribution, PlaybackResult, PlaybackStop};
use acacia_core::{Asset, AssetId};
use acacia_curve::Ease;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::handle::UntypedHandle;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

use super::*;
use crate::montage::*;
use acacia_scripting_ffi::domain_commands::flush_domain_commands;

const REJECT: u8 = 0;
const BLEND_OUT: u8 = 1;
const STOP_FADE: u8 = 0;
const STOP_NOW: u8 = 1;
const NO_OWNER: u64 = 0;

struct Scene {
    world: InstalledWorld<World>,
    entity: Entity,
    montage: u64,
}

impl Drop for Scene {
    fn drop(&mut self) {
        exit_deferred();
        acacia_scripting_ffi::domain_commands::clear_domain_commands();
    }
}

fn montage_asset() -> Montage3D {
    let blend = |duration| BlendParams {
        duration,
        curve: Ease::Linear,
    };
    let section = |name: &str, next: Option<&str>| {
        engine::montage_section_new(
            name.to_string(),
            AssetId::NIL.into(),
            0.0,
            1.0,
            next.map(str::to_string),
            1.0,
            Vec::new(),
        )
    };
    engine::montage_new(
        "UpperBody".to_string(),
        vec![section("Intro", Some("Outro")), section("Outro", None)],
        2.0,
        blend(0.0),
        blend(0.5),
        0.0,
        false,
        Default::default(),
    )
}

fn scene() -> Scene {
    scene_of(montage_asset())
}

fn scene_of(asset: Montage3D) -> Scene {
    let mut layout = ParameterLayout::default();
    parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    parameter_layout_bool_names_mut(&mut layout).insert("armed".into(), 0);
    parameter_layout_int_names_mut(&mut layout).insert("combo".into(), 0);
    parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 0);

    let id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(acacia_animation3d::montage::Montage3DLoader);
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"acacia.animation3d.montage\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/montage.acaciadata\"]\n"
    );
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    let bytes = typed_payload::encode(Montage3D::TYPE_NAME, &asset).expect("encode montage");
    let handle = server.load_from_bytes::<Montage3D>(id, &bytes);
    server.process_dependencies();
    assert_eq!(handle.state(), AssetState::Loaded);
    let montage = alloc_asset_handle(UntypedHandle::from_typed(&handle));

    let mut world = Box::new(World::new());
    world.insert_resource(server);
    let entity = world.spawn();
    world.insert(entity, engine::animator_new(AssetId::NIL, 0, &layout));
    let Ok(world) = InstalledWorld::install(world, |world| world) else {
        panic!("a world is already bound on this thread");
    };
    Scene { world, entity, montage }
}

impl Scene {
    fn ffi(&self) -> FfiEntity {
        self.entity.into()
    }

    fn play_as(&self, owner: u64, replacement: u8, on_owner_exit: u8) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: u64::MAX };
        let status = acacia_animator3d_play_montage(
            self.ffi(),
            self.montage,
            1.0,
            owner,
            replacement,
            on_owner_exit,
            Out::from(&mut out),
        );
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn play(&self, replacement: u8) -> FfiPlaybackHandle {
        self.play_as(NO_OWNER, replacement, STOP_FADE)
    }

    fn play_authored(&self, owner: u64) -> FfiPlaybackHandle {
        let mut out = FfiPlaybackHandle { id: u64::MAX };
        let status = acacia_animator3d_play_montage_authored(self.ffi(), self.montage, 1.0, owner, Out::from(&mut out));
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn query(&self, handle: FfiPlaybackHandle) -> (u8, u8) {
        let mut out = FfiPlaybackStatus {
            result: 255,
            contribution: 255,
        };
        let status = acacia_animator3d_query_playback(self.ffi(), handle, Out::from(&mut out));
        assert_eq!(status, StatusCode::Ok);
        (out.result, out.contribution)
    }

    /// Lend the world to host code, as the engine does between script calls.
    fn host<R>(&mut self, f: impl FnOnce(&mut World) -> R) -> R {
        self.world.with_owner(f).expect("the scene's world is installed")
    }

    fn flush(&mut self) {
        exit_deferred();
        self.host(flush_domain_commands);
    }

    fn animator<R>(&mut self, f: impl FnOnce(&Animator3D) -> R) -> R {
        let entity = self.entity;
        self.host(|world| f(&world.get_component::<Animator3D>(entity).unwrap()))
    }

    fn speed(&mut self) -> f32 {
        self.animator(|animator| engine::animator_parameters(animator).float(0))
    }
}

const ACTIVE: u8 = PlaybackResult::Active as u8;
const COMPLETED: u8 = PlaybackResult::Completed as u8;
const INTERRUPTED: u8 = PlaybackResult::Interrupted as u8;
const CANCELLED: u8 = PlaybackResult::Cancelled as u8;
const LOST: u8 = PlaybackResult::TargetLost as u8;
const REJECTED: u8 = PlaybackResult::Rejected as u8;
const UNKNOWN: u8 = PlaybackResult::Unknown as u8;
const NONE: u8 = PlaybackContribution::None as u8;
const SHOWN: u8 = PlaybackContribution::Active as u8;
const OUTGOING: u8 = PlaybackContribution::Outgoing as u8;

#[test]
fn numeric_results_are_the_managed_contract() {
    crate::register();
    assert_eq!(
        (UNKNOWN, ACTIVE, COMPLETED, INTERRUPTED, CANCELLED, LOST, REJECTED),
        (0, 1, 2, 3, 4, 5, 6)
    );
    assert_eq!((NONE, SHOWN, OUTGOING), (0, 1, 2));
}

#[test]
fn a_deferred_play_returns_a_usable_handle_before_it_applies() {
    crate::register();
    let mut scene = scene();
    enter_deferred();
    let handle = scene.play(REJECT);
    assert_ne!(handle.id, 0);
    assert_eq!(scene.query(handle), (ACTIVE, NONE));
    assert!(!scene.animator(|animator| engine::animator_is_montage_active(animator, "UpperBody")));

    scene.flush();
    assert_eq!(scene.query(handle), (ACTIVE, SHOWN));
    assert_eq!(
        scene.animator(|animator| acacia_core::__private::playback::handle_value(
            engine::animator_montage_instances(animator)["UpperBody"].handle
        )),
        handle.id
    );
}

#[test]
fn deferred_plays_keep_their_own_handles_in_call_order() {
    crate::register();
    let mut scene = scene();
    enter_deferred();
    let first = scene.play(REJECT);
    let second = scene.play(BLEND_OUT);
    let refused = scene.play(REJECT);
    assert_eq!(
        [first.id, second.id, refused.id],
        [first.id, first.id + 1, first.id + 2]
    );

    scene.flush();
    assert_eq!(scene.query(first), (INTERRUPTED, OUTGOING));
    assert_eq!(scene.query(second), (ACTIVE, SHOWN));
    assert_eq!(scene.query(refused), (REJECTED, NONE));
}

#[test]
fn a_play_naming_no_policy_takes_the_one_authored_on_the_montage() {
    crate::register();
    for (replacement, held, incoming) in [
        (SlotReplacement::Reject, (ACTIVE, SHOWN), (REJECTED, NONE)),
        (SlotReplacement::BlendOut, (INTERRUPTED, OUTGOING), (ACTIVE, SHOWN)),
        (SlotReplacement::Cut, (INTERRUPTED, NONE), (ACTIVE, SHOWN)),
    ] {
        let base = montage_asset();
        let asset = engine::montage_new(
            engine::montage_slot(&base).to_string(),
            engine::montage_sections(&base).to_vec(),
            engine::montage_duration(&base),
            engine::montage_blend_in(&base),
            engine::montage_blend_out(&base),
            engine::montage_blend_out_trigger(&base),
            engine::montage_root_motion(&base),
            acacia_animation3d::montage::MontageInterruption {
                replacement,
                ..engine::montage_interruption(&base)
            },
        );
        let scene = scene_of(asset);
        let first = scene.play_authored(NO_OWNER);
        let second = scene.play_authored(NO_OWNER);
        assert_eq!(scene.query(first), held, "{replacement:?}");
        assert_eq!(scene.query(second), incoming, "{replacement:?}");
    }
}

#[test]
fn an_owner_ending_stops_its_playback_as_the_montage_authored() {
    crate::register();
    for (on_owner_exit, outgoing) in [(PlaybackStop::BlendOut, 1), (PlaybackStop::Immediate, 0)] {
        let base = montage_asset();
        let asset = engine::montage_new(
            engine::montage_slot(&base).to_string(),
            engine::montage_sections(&base).to_vec(),
            engine::montage_duration(&base),
            engine::montage_blend_in(&base),
            engine::montage_blend_out(&base),
            engine::montage_blend_out_trigger(&base),
            engine::montage_root_motion(&base),
            acacia_animation3d::montage::MontageInterruption {
                on_owner_exit,
                ..engine::montage_interruption(&base)
            },
        );
        let mut scene = scene_of(asset);
        scene.play_authored(7);
        assert_eq!(acacia_animator3d_release_playback_owner(scene.ffi(), 7), StatusCode::Ok);
        assert!(!scene.animator(|animator| engine::animator_is_montage_active(animator, "UpperBody")));
        assert_eq!(
            scene.animator(|animator| engine::animator_outgoing_montages(animator).len()),
            outgoing
        );
    }
}

#[test]
fn direct_and_deferred_stops_mean_the_same() {
    crate::register();
    let mut scene = scene();
    let direct = scene.play(REJECT);
    assert_eq!(
        acacia_animator3d_stop_playback(scene.ffi(), direct, STOP_FADE),
        StatusCode::Ok
    );
    assert_eq!(scene.query(direct), (CANCELLED, OUTGOING));

    let deferred = scene.play(REJECT);
    enter_deferred();
    assert_eq!(
        acacia_animator3d_stop_playback(scene.ffi(), deferred, STOP_NOW),
        StatusCode::Ok
    );
    assert_eq!(scene.query(deferred), (ACTIVE, SHOWN));
    scene.flush();
    assert_eq!(scene.query(deferred), (CANCELLED, NONE));
}

#[test]
fn a_gone_target_reads_target_lost_and_cleanup_still_succeeds() {
    crate::register();
    let mut scene = scene();
    let handle = scene.play(REJECT);
    let entity = scene.entity;
    for despawn in [false, true] {
        if despawn {
            scene.host(|world| world.despawn(entity));
        } else {
            scene.host(|world| world.remove_component::<Animator3D>(entity));
        }
        assert_eq!(scene.query(handle), (LOST, NONE));
        assert_eq!(
            acacia_animator3d_stop_playback(scene.ffi(), handle, STOP_FADE),
            StatusCode::Ok
        );
        assert_eq!(acacia_animator3d_release_playback(scene.ffi(), handle), StatusCode::Ok);
        assert_eq!(acacia_animator3d_release_playback_owner(scene.ffi(), 5), StatusCode::Ok);
    }

    enter_deferred();
    assert_eq!(
        acacia_animator3d_stop_playback(scene.ffi(), handle, STOP_FADE),
        StatusCode::Ok
    );
    assert_eq!(acacia_animator3d_release_playback(scene.ffi(), handle), StatusCode::Ok);
    scene.flush();
}

#[test]
fn an_empty_handle_reads_unknown_even_on_a_gone_target() {
    crate::register();
    let mut scene = scene();
    assert_eq!(scene.query(FfiPlaybackHandle { id: 0 }), (UNKNOWN, NONE));
    let entity = scene.entity;
    scene.host(|world| world.despawn(entity));
    assert_eq!(scene.query(FfiPlaybackHandle { id: 0 }), (UNKNOWN, NONE));
}

#[test]
fn malformed_requests_are_refused_and_nothing_is_queued() {
    crate::register();
    let mut scene = scene();
    let handle = scene.play(REJECT);
    let mut out = FfiPlaybackHandle { id: 0 };
    let play = |montage, speed, replacement, exit, out: Out<'_, FfiPlaybackHandle>| {
        acacia_animator3d_play_montage(scene.ffi(), montage, speed, 0, replacement, exit, out)
    };
    let invalid = StatusCode::InvalidArgument;
    assert_eq!(play(scene.montage, 1.0, 9, 0, Out::from(&mut out)), invalid);
    assert_eq!(play(scene.montage, 1.0, 0, 9, Out::from(&mut out)), invalid);
    assert_eq!(play(scene.montage, f32::NAN, 0, 0, Out::from(&mut out)), invalid);
    assert_eq!(play(u64::MAX, 1.0, 0, 0, Out::from(&mut out)), invalid);
    assert_eq!(play(scene.montage, 1.0, 0, 0, Out::null()), invalid);
    assert_eq!(acacia_animator3d_stop_playback(scene.ffi(), handle, 9), invalid);
    assert_eq!(
        acacia_animator3d_query_playback(scene.ffi(), handle, Out::null()),
        invalid
    );
    assert_eq!(scene.query(handle), (ACTIVE, SHOWN));
    scene.flush();
    assert_eq!(scene.query(handle), (ACTIVE, SHOWN));
}

#[test]
fn releasing_reclaims_the_result_direct_and_deferred() {
    crate::register();
    let mut scene = scene();
    let direct = scene.play(BLEND_OUT);
    let deferred = scene.play(BLEND_OUT);
    assert_eq!(acacia_animator3d_release_playback(scene.ffi(), direct), StatusCode::Ok);
    assert_eq!(scene.query(direct), (UNKNOWN, NONE));

    enter_deferred();
    assert_eq!(
        acacia_animator3d_release_playback(scene.ffi(), deferred),
        StatusCode::Ok
    );
    assert_eq!(scene.query(deferred), (ACTIVE, SHOWN));
    scene.flush();
    assert_eq!(scene.query(deferred), (UNKNOWN, NONE));
    assert!(scene.animator(|animator| engine::animator_is_montage_active(animator, "UpperBody")));
}

#[test]
fn releasing_an_owner_stops_its_playback_and_withdraws_its_overrides() {
    crate::register();
    let mut scene = scene();
    let name = "speed";
    enter_deferred();
    let handle = scene.play_as(7, REJECT, STOP_NOW);
    // SAFETY: `name` holds 5 readable bytes for the call.
    let status = unsafe { acacia_animator3d_set_owned_float(scene.ffi(), 7, name.as_ptr(), 5, 4.0) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(scene.speed(), 0.0);
    scene.flush();
    assert_eq!(scene.speed(), 4.0);
    assert_eq!(scene.query(handle), (ACTIVE, SHOWN));

    enter_deferred();
    assert_eq!(acacia_animator3d_release_playback_owner(scene.ffi(), 7), StatusCode::Ok);
    scene.flush();
    assert_eq!(scene.speed(), 0.0);
    assert_eq!(scene.query(handle), (UNKNOWN, NONE));
    assert!(!scene.animator(|animator| engine::animator_is_montage_active(animator, "UpperBody")));
    assert!(scene.animator(|animator| engine::animator_outgoing_montages(animator).is_empty()));
}

#[test]
fn owned_writes_cover_every_kind_and_report_bad_ones() {
    crate::register();
    let mut scene = scene();
    let aim = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
    // SAFETY: Each name pointer holds the length passed with it.
    unsafe {
        let ok = StatusCode::Ok;
        assert_eq!(
            acacia_animator3d_set_owned_bool(scene.ffi(), 1, "armed".as_ptr(), 5, 1),
            ok
        );
        assert_eq!(
            acacia_animator3d_set_owned_int(scene.ffi(), 1, "combo".as_ptr(), 5, 6),
            ok
        );
        assert_eq!(
            acacia_animator3d_set_owned_vec3(scene.ffi(), 1, "aim".as_ptr(), 3, Some(&aim)),
            ok
        );

        let invalid = StatusCode::InvalidArgument;
        assert_eq!(
            acacia_animator3d_set_owned_float(scene.ffi(), 0, "speed".as_ptr(), 5, 1.0),
            invalid
        );
        assert_eq!(
            acacia_animator3d_set_owned_float(scene.ffi(), 1, "armed".as_ptr(), 5, 1.0),
            invalid
        );
        assert_eq!(
            acacia_animator3d_set_owned_float(scene.ffi(), 1, "speed".as_ptr(), 5, f32::NAN),
            invalid
        );
        assert_eq!(
            acacia_animator3d_set_owned_vec3(scene.ffi(), 1, "aim".as_ptr(), 3, None),
            invalid
        );
    }
    let written = scene.animator(|animator| {
        let parameters = engine::animator_parameters(animator);
        (parameters.bool_val(0), parameters.int(0), parameters.vec3(0).x)
    });
    assert_eq!(written, (true, 6, 1.0));
    assert_eq!(acacia_animator3d_release_playback_owner(scene.ffi(), 1), StatusCode::Ok);
    let withdrawn = scene.animator(|animator| {
        let parameters = engine::animator_parameters(animator);
        (parameters.bool_val(0), parameters.int(0), parameters.vec3(0).x)
    });
    assert_eq!(withdrawn, (false, 0, 0.0));
    scene.flush();
}

#[test]
fn a_jump_reports_what_a_deferred_jump_can_only_ignore() {
    crate::register();
    let mut scene = scene();
    let handle = scene.play(REJECT);
    let entity = scene.ffi();
    let jump = move |handle, section: &str| {
        // SAFETY: `section` holds `section.len()` readable bytes for the call.
        unsafe { acacia_animator3d_montage_jump(entity, handle, section.as_ptr(), section.len() as i32) }
    };
    let current_section =
        |scene: &mut Scene| scene.animator(|a| engine::animator_montage_instances(a)["UpperBody"].current_section);
    assert_eq!(jump(handle, "Missing"), StatusCode::InvalidArgument);
    assert_eq!(jump(FfiPlaybackHandle { id: 99 }, "Outro"), StatusCode::InvalidArgument);
    assert_eq!(jump(handle, "Outro"), StatusCode::Ok);
    assert_eq!(current_section(&mut scene), 1);

    let replaced = scene.play(BLEND_OUT);
    assert_eq!(jump(handle, "Outro"), StatusCode::InvalidArgument);

    enter_deferred();
    assert_eq!(jump(handle, "Outro"), StatusCode::Ok);
    assert_eq!(jump(replaced, "Missing"), StatusCode::Ok);
    assert_eq!(jump(replaced, "Outro"), StatusCode::Ok);
    scene.flush();
    assert_eq!(current_section(&mut scene), 1);
}
