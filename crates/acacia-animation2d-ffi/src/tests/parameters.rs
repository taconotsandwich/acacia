//! `Animator2D` parameter exports by interned name.

use std::sync::Arc;

use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
};
use acacia_animation2d::graph::{AnimationGraph2DDescriptor, AnimationNode2DDescriptor, compile_descriptor_2d};
use acacia_animation2d::{AnimationPlugin2D, Animator2D, engine};
use acacia_app::App;
use acacia_benchmark_support::{allocations_during, bytes_allocated_during};
use acacia_core::{AssetId, Entity};
use acacia_ffi_abi::{IdOut, Out};
use acacia_loader::{Handle, UntypedHandle};
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, FfiVec2, StatusCode};
use acacia_value::Value;

use super::graph::{one_bone_skeleton, raw};
use crate::*;

const FLOAT: (AnimationParameterKind, Value) = (AnimationParameterKind::Float, Value::Float(0.0));
const BOOL: (AnimationParameterKind, Value) = (AnimationParameterKind::Bool, Value::Bool(false));
const INT: (AnimationParameterKind, Value) = (AnimationParameterKind::Int, Value::Int(0));
const TRIGGER: (AnimationParameterKind, Value) = (AnimationParameterKind::Trigger, Value::Bool(false));

fn animation_app() -> App {
    crate::register();
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app
}

/// An animator that met a graph declaring `parameters`.
fn spawn_animator(app: &mut App, parameters: &[(&str, (AnimationParameterKind, Value))]) -> Entity {
    let graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: parameters
            .iter()
            .zip(1..)
            .map(|((name, (kind, default_value)), id)| AnimationParameterDescriptor {
                id: AnimationParameterId(id),
                name: (*name).into(),
                kind: *kind,
                default_value: default_value.clone(),
            })
            .collect(),
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    })
    .unwrap();
    let skeleton = Arc::new(one_bone_skeleton(Vec::new()));
    let mut animator = engine::animator_2d_new(Handle::from_loaded(AssetId::new(), skeleton));
    engine::animator_2d_set_graph_handle(&mut animator, Handle::from_loaded(AssetId::new(), Arc::new(graph)));
    let entity = app.world.spawn();
    app.world.add_component(entity, animator);
    app.schedule
        .run_frame(&mut app.world, acacia_ecs::FrameExecution::UpdateOnly);
    entity
}

fn float(entity: Entity, name: &str) -> (StatusCode, f32) {
    let mut out = f32::MIN;
    let status = acacia_animator2d_get_float(entity.into(), raw(name), Out::from(&mut out));
    (status, out)
}

#[test]
fn a_number_no_name_was_interned_as_names_no_parameter() {
    let mut app = animation_app();
    let entity = spawn_animator(&mut app, &[("speed", FLOAT)]);
    enter_world(&mut app.world, |_| {
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
            }
            for parameter in [0, u32::MAX] {
                let status = acacia_animator2d_set_float(entity.into(), parameter, 1.0);
                assert_eq!(status, StatusCode::InvalidArgument);
                assert_eq!(peek_last_error(), "unknown float animation parameter");
                let mut out = f32::MIN;
                let status = acacia_animator2d_get_float(entity.into(), parameter, Out::from(&mut out));
                assert_eq!(status, StatusCode::InvalidArgument);
                assert_eq!(out, f32::MIN);
            }
        }
        exit_deferred();
    })
    .expect("no world is bound");
    clear_commands();
}

#[test]
fn a_name_reaches_its_own_kind_and_slot_in_each_animator_graph() {
    let mut app = animation_app();
    let first = spawn_animator(
        &mut app,
        &[("speed", FLOAT), ("armed", BOOL), ("combo", INT), ("go", TRIGGER)],
    );
    let second = spawn_animator(&mut app, &[("lean", FLOAT), ("speed", FLOAT), ("armed", INT)]);
    let (speed, lean, armed) = (raw("speed"), raw("lean"), raw("armed"));
    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_animator2d_set_float(first.into(), speed, 2.0), StatusCode::Ok);
        assert_eq!(acacia_animator2d_set_float(second.into(), speed, 3.0), StatusCode::Ok);
        assert_eq!(acacia_animator2d_set_float(second.into(), lean, 4.0), StatusCode::Ok);
        assert_eq!(float(first, "speed"), (StatusCode::Ok, 2.0));
        assert_eq!(float(second, "speed"), (StatusCode::Ok, 3.0));
        assert_eq!(float(second, "lean"), (StatusCode::Ok, 4.0));
        assert_eq!(float(first, "lean").0, StatusCode::InvalidArgument);

        assert_eq!(acacia_animator2d_set_bool(first.into(), armed, 1), StatusCode::Ok);
        assert_eq!(
            acacia_animator2d_set_bool(second.into(), armed, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "unknown bool animation parameter");
        assert_eq!(acacia_animator2d_set_int(second.into(), armed, 5), StatusCode::Ok);
        assert_eq!(
            acacia_animator2d_set_int(first.into(), armed, 5),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "unknown int animation parameter");
        let (mut flag, mut count) = (u8::MAX, i32::MIN);
        assert_eq!(
            acacia_animator2d_get_bool(first.into(), armed, Out::from(&mut flag)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator2d_get_int(second.into(), armed, Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!((flag, count), (1, 5));

        assert_eq!(acacia_animator2d_set_trigger(first.into(), raw("go")), StatusCode::Ok);
        assert_eq!(
            acacia_animator2d_set_trigger(first.into(), speed),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "unknown trigger animation parameter");
    })
    .expect("no world is bound");
}

#[test]
fn a_getter_without_an_output_reports_the_argument() {
    let mut app = animation_app();
    let entity = spawn_animator(&mut app, &[("speed", FLOAT), ("armed", BOOL), ("combo", INT)]);
    enter_world(&mut app.world, |_| {
        for status in [
            acacia_animator2d_get_float(entity.into(), raw("speed"), Out::null()),
            acacia_animator2d_get_bool(entity.into(), raw("armed"), Out::null()),
            acacia_animator2d_get_int(entity.into(), raw("combo"), Out::null()),
        ] {
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "out: null pointer");
        }
    })
    .expect("no world is bound");
}

#[test]
fn a_deferred_write_is_checked_at_once_and_read_back_before_and_after_it_lands() {
    let mut app = animation_app();
    let entity = spawn_animator(&mut app, &[("lean", FLOAT), ("speed", FLOAT)]);
    enter_world(&mut app.world, |_| {
        begin_script_overlay();
        enter_deferred();
        assert_eq!(
            acacia_animator2d_set_float(entity.into(), raw("missing"), 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator2d_set_float(entity.into(), raw("speed"), f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator2d_set_float(entity.into(), raw("speed"), 3.25),
            StatusCode::Ok
        );
        assert_eq!(float(entity, "speed"), (StatusCode::Ok, 3.25));
        assert_eq!(float(entity, "lean"), (StatusCode::Ok, 0.0));
        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");

    flush_core_commands(&mut app.world);
    enter_world(&mut app.world, |_| {
        assert_eq!(float(entity, "speed"), (StatusCode::Ok, 3.25));
        assert_eq!(float(entity, "lean"), (StatusCode::Ok, 0.0));
    })
    .expect("no world is bound");
    assert!(app.world.get_component::<Animator2D>(entity).is_some());
    clear_commands();
}

fn dispatch(app: &mut App, script: impl FnOnce()) {
    enter_world(&mut app.world, |_| {
        begin_script_overlay();
        enter_deferred();
        script();
        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");
}

fn set_float(entity: Entity, name: &str, value: f32) {
    assert_eq!(
        acacia_animator2d_set_float(entity.into(), raw(name), value),
        StatusCode::Ok
    );
}

fn set_owned_float(entity: Entity, name: &str, value: f32) -> StatusCode {
    // SAFETY: The pointer and length are those of a live string.
    unsafe { acacia_animator2d_set_owned_float(entity.into(), 7, name.as_ptr(), name.len() as i32, value) }
}

#[test]
fn a_dispatch_reads_the_newest_write_of_a_parameter_whichever_call_made_it() {
    let mut app = animation_app();
    let entity = spawn_animator(&mut app, &[("speed", FLOAT), ("armed", BOOL), ("combo", INT)]);
    dispatch(&mut app, || {
        set_float(entity, "speed", 1.0);
        set_float(entity, "speed", 2.0);
        assert_eq!(
            acacia_animator2d_set_bool(entity.into(), raw("armed"), 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator2d_set_int(entity.into(), raw("combo"), 5),
            StatusCode::Ok
        );

        assert_eq!(acacia_animator2d_set_speed(entity.into(), 0.5), StatusCode::Ok);
        assert_eq!(float(entity, "speed"), (StatusCode::Ok, 2.0));
        let (mut flag, mut count, mut rate) = (u8::MAX, i32::MIN, f32::MIN);
        assert_eq!(
            acacia_animator2d_get_bool(entity.into(), raw("armed"), Out::from(&mut flag)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator2d_get_int(entity.into(), raw("combo"), Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator2d_get_speed(entity.into(), Out::from(&mut rate)),
            StatusCode::Ok
        );
        assert_eq!((flag, count, rate), (1, 5, 0.5));

        set_float(entity, "speed", 3.0);
        assert_eq!(float(entity, "speed"), (StatusCode::Ok, 3.0));
    });
    clear_commands();
    dispatch(&mut app, || {
        set_float(entity, "speed", 4.0);
        assert_eq!(set_owned_float(entity, "speed", 5.0), StatusCode::Ok);
        assert_eq!(float(entity, "speed"), (StatusCode::Ok, 5.0));
        assert_eq!(set_owned_float(entity, "missing", 6.0), StatusCode::InvalidArgument);
        assert_eq!(float(entity, "speed"), (StatusCode::Ok, 5.0));
        set_float(entity, "speed", 7.0);
        assert_eq!(float(entity, "speed"), (StatusCode::Ok, 7.0));
    });
    clear_commands();
    acacia_scripting_ffi::domain_commands::clear_domain_commands();
}

/// Every read of an animator property, playback or parameter.
fn read_everything(entity: Entity, [speed, armed, combo]: [u32; 3]) -> [StatusCode; 15] {
    let entity: FfiEntity = entity.into();
    let zero = FfiVec2 { x: 0.0, y: 0.0 };
    let (mut byte, mut has, mut int, mut len, mut real) = (0u8, 0u8, 0i32, 0u32, 0.0f32);
    let (mut position, mut scale, mut shear) = (zero, zero, zero);
    let (mut graph, mut clock) = ([0u8; 16], [0u8; 64]);
    let mut playback = FfiPlaybackHandle { id: 0 };
    let tag = "none";
    [
        acacia_animator2d_get_float(entity, speed, Out::from(&mut real)),
        acacia_animator2d_get_bool(entity, armed, Out::from(&mut byte)),
        acacia_animator2d_get_int(entity, combo, Out::from(&mut int)),
        acacia_animator2d_graph(entity, IdOut::from(&mut graph)),
        acacia_animator2d_get_auto_play(entity, Out::from(&mut byte)),
        acacia_animator2d_get_speed(entity, Out::from(&mut real)),
        acacia_animator2d_get_update_mode(entity, Out::from(&mut byte)),
        acacia_animator2d_get_flip_x(entity, Out::from(&mut byte)),
        acacia_animator2d_get_flip_y(entity, Out::from(&mut byte)),
        // SAFETY: The buffer and its capacity are those of a live array.
        unsafe { acacia_animator2d_get_clock(entity, clock.as_mut_ptr(), clock.len() as i32, Out::from(&mut len)) },
        // SAFETY: The pointer and length are those of a live string.
        unsafe { acacia_animator2d_is_tag_active(entity, tag.as_ptr(), tag.len() as i32, Out::from(&mut byte)) },
        acacia_animator2d_get_track_playback(entity, 0, Out::from(&mut playback)),
        acacia_animator2d_get_track_time(entity, 0, Out::from(&mut has), Out::from(&mut real)),
        acacia_animator2d_get_track_speed(entity, 0, Out::from(&mut has), Out::from(&mut real)),
        acacia_animator2d_get_bone_local_pose(
            entity,
            0,
            Out::from(&mut has),
            Out::from(&mut position),
            Out::from(&mut real),
            Out::from(&mut scale),
            Out::from(&mut shear),
        ),
    ]
}

#[test]
fn reading_an_animator_copies_nothing() {
    let mut app = animation_app();
    let entity = spawn_animator(&mut app, &[("speed", FLOAT), ("armed", BOOL), ("combo", INT)]);
    let names = [raw("speed"), raw("armed"), raw("combo")];
    let read_without_allocating = |state: &str| {
        let (statuses, allocations) = allocations_during(|| read_everything(entity, names));
        assert_eq!(statuses, [StatusCode::Ok; 15], "{state}");
        assert_eq!(allocations, 0, "{state}");
    };
    enter_world(&mut app.world, |_| read_without_allocating("immediate")).expect("no world is bound");
    dispatch(&mut app, || {
        read_without_allocating("deferred");
        set_float(entity, "speed", 1.0);
        read_without_allocating("after a parameter set");
        assert_eq!(acacia_animator2d_set_speed(entity.into(), 0.5), StatusCode::Ok);
        read_without_allocating("after a property set");
    });
    clear_commands();
}

#[test]
fn a_dispatch_copies_an_animator_once_and_for_no_parameter_set() {
    let mut app = animation_app();
    let entity = spawn_animator(&mut app, &[("speed", FLOAT), ("lean", FLOAT)]);
    let (_copy, copied) = {
        let animator = app.world.get_component::<Animator2D>(entity).unwrap();
        bytes_allocated_during(|| Box::new(Clone::clone(&*animator)))
    };
    let (speed, lean) = (raw("speed"), raw("lean"));
    dispatch(&mut app, || {
        assert_eq!(acacia_animator2d_set_float(entity.into(), lean, 1.0), StatusCode::Ok);
        let (status, set) = bytes_allocated_during(|| acacia_animator2d_set_float(entity.into(), speed, 1.0));
        assert_eq!(status, StatusCode::Ok);
        assert!(set < copied, "a parameter set allocated {set} of {copied} bytes");

        assert_eq!(acacia_animator2d_set_speed(entity.into(), 0.5), StatusCode::Ok);
        let (status, again) = bytes_allocated_during(|| acacia_animator2d_set_speed(entity.into(), 0.25));
        assert_eq!(status, StatusCode::Ok);
        assert!(
            again < copied,
            "a second property set allocated {again} of {copied} bytes"
        );
    });
    clear_commands();
}

#[test]
fn a_graph_answers_for_the_parameters_it_declares() {
    let graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "combo".into(),
            kind: AnimationParameterKind::Int,
            default_value: Value::Int(0),
        }],
        slots: Vec::new(),
        nodes: vec![AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
        source_nodes: Vec::new(),
    })
    .unwrap();
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&Handle::from_loaded(
        AssetId::new(),
        Arc::new(graph),
    )));
    let kind = |handle: u64, name: &str| {
        let mut out = u8::MAX;
        // SAFETY: `name` outlives the call.
        let status = unsafe {
            acacia_animation_graph2d_parameter_kind(handle, name.as_ptr(), name.len() as i32, Out::from(&mut out))
        };
        (status, out)
    };
    assert_eq!(kind(handle, "combo"), (StatusCode::Ok, 2));
    assert_eq!(kind(handle, "speed"), (StatusCode::InvalidArgument, u8::MAX));
    assert_eq!(peek_last_error(), "unknown parameter");
    assert_eq!(kind(0, "combo"), (StatusCode::NotReady, u8::MAX));
    assert_eq!(peek_last_error(), "animation graph is not loaded");
}
