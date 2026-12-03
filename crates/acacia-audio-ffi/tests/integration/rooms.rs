//! FFI round-trip, deferred command, and schema validation tests for `AudioRoom` and `AudioPortal`.

use acacia_audio::{AudioPortal, AudioRoom};
use acacia_audio_ffi::{
    acacia_audio_portal_get_back_room, acacia_audio_portal_get_front_room, acacia_audio_portal_get_name,
    acacia_audio_portal_get_openness, acacia_audio_portal_set_back_room, acacia_audio_portal_set_front_room,
    acacia_audio_portal_set_name, acacia_audio_portal_set_openness, acacia_audio_portal_validate,
    acacia_audio_room_get_name, acacia_audio_room_get_room_tone, acacia_audio_room_get_room_tone_volume,
    acacia_audio_room_get_wall_material, acacia_audio_room_set_name, acacia_audio_room_set_room_tone,
    acacia_audio_room_set_room_tone_volume, acacia_audio_room_set_wall_material, acacia_audio_room_validate,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};

use super::support::{audio_world, reset_dispatch_state};

fn read_str(read_fn: impl FnOnce(*mut u8, i32, Out<'_, i32>) -> StatusCode) -> Result<String, StatusCode> {
    let mut buf = [0u8; 64];
    let mut len = 0i32;
    let status = read_fn(buf.as_mut_ptr(), buf.len() as i32, Out::from(&mut len));
    if status != StatusCode::Ok {
        return Err(status);
    }
    Ok(std::str::from_utf8(&buf[..len as usize]).unwrap().to_owned())
}

fn read_opt_str(
    read_fn: impl FnOnce(Out<'_, u8>, *mut u8, i32, Out<'_, i32>) -> StatusCode,
) -> Result<Option<String>, StatusCode> {
    let mut has = 0u8;
    let mut buf = [0u8; 64];
    let mut len = 0i32;
    let status = read_fn(
        Out::from(&mut has),
        buf.as_mut_ptr(),
        buf.len() as i32,
        Out::from(&mut len),
    );
    if status != StatusCode::Ok {
        return Err(status);
    }
    if has == 0 {
        return Ok(None);
    }
    Ok(Some(std::str::from_utf8(&buf[..len as usize]).unwrap().to_owned()))
}

#[test]
fn audio_room_ffi_round_trips_and_validates() {
    reset_dispatch_state();
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioRoom>("AudioRoom");
    let entity = world.spawn();
    world.add_component(entity, AudioRoom::default());
    let ffi = entity.into();

    enter_world(&mut world, |scope| {
        assert_eq!(acacia_audio_room_validate(ffi), StatusCode::Ok);
        assert_eq!(acacia_audio_room_set_name(ffi, std::ptr::null(), 0), StatusCode::Ok);
        assert_eq!(acacia_audio_room_validate(ffi), StatusCode::InvalidArgument);

        assert_eq!(acacia_audio_room_set_name(ffi, "Hall".as_ptr(), 4), StatusCode::Ok);
        assert_eq!(
            acacia_audio_room_set_room_tone(ffi, 1, "audio://amb".as_ptr(), 11),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_room_set_room_tone_volume(ffi, 0.75), StatusCode::Ok);
        assert_eq!(
            acacia_audio_room_set_wall_material(ffi, 1, "audio://brick".as_ptr(), 13),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_room_validate(ffi), StatusCode::Ok);

        assert_eq!(
            read_str(|b, c, l| acacia_audio_room_get_name(ffi, b, c, l)).unwrap(),
            "Hall"
        );
        assert_eq!(
            read_opt_str(|h, b, c, l| acacia_audio_room_get_room_tone(ffi, h, b, c, l)).unwrap(),
            Some("audio://amb".to_string())
        );
        assert_eq!(
            read_opt_str(|h, b, c, l| acacia_audio_room_get_wall_material(ffi, h, b, c, l)).unwrap(),
            Some("audio://brick".to_string())
        );
        let mut vol = 0.0f32;
        assert_eq!(
            acacia_audio_room_get_room_tone_volume(ffi, Out::from(&mut vol)),
            StatusCode::Ok
        );
        assert!((vol - 0.75).abs() < f32::EPSILON);

        enter_deferred();
        begin_script_overlay();
        assert_eq!(
            acacia_audio_room_set_room_tone(ffi, 0, std::ptr::null(), 0),
            StatusCode::Ok
        );
        assert_eq!(
            read_opt_str(|h, b, c, l| acacia_audio_room_get_room_tone(ffi, h, b, c, l)).unwrap(),
            None
        );
        scope.with_mut(|w| {
            assert_eq!(
                w.get_component::<AudioRoom>(entity).unwrap().room_tone.as_deref(),
                Some("audio://amb")
            );
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        scope.with_mut(|w| {
            assert_eq!(w.get_component::<AudioRoom>(entity).unwrap().room_tone, None);
        });
        assert_eq!(
            acacia_audio_room_set_room_tone_volume(ffi, -0.5),
            StatusCode::InvalidArgument
        );
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn audio_portal_ffi_round_trips_and_validates() {
    reset_dispatch_state();
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioPortal>("AudioPortal");
    let entity = world.spawn();
    world.add_component(entity, AudioPortal::default());
    let ffi = entity.into();

    enter_world(&mut world, |_scope| {
        assert_eq!(acacia_audio_portal_validate(ffi), StatusCode::InvalidArgument);

        assert_eq!(acacia_audio_portal_set_name(ffi, "Door".as_ptr(), 4), StatusCode::Ok);
        assert_eq!(
            acacia_audio_portal_set_front_room(ffi, 1, "Hall".as_ptr(), 4),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_portal_set_back_room(ffi, 1, "Kitchen".as_ptr(), 7),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_portal_set_openness(ffi, 0.5), StatusCode::Ok);
        assert_eq!(acacia_audio_portal_validate(ffi), StatusCode::Ok);

        assert_eq!(
            read_str(|b, c, l| acacia_audio_portal_get_name(ffi, b, c, l)).unwrap(),
            "Door"
        );
        assert_eq!(
            read_opt_str(|h, b, c, l| acacia_audio_portal_get_front_room(ffi, h, b, c, l)).unwrap(),
            Some("Hall".to_string())
        );
        assert_eq!(
            read_opt_str(|h, b, c, l| acacia_audio_portal_get_back_room(ffi, h, b, c, l)).unwrap(),
            Some("Kitchen".to_string())
        );
        let mut openness = 0.0f32;
        assert_eq!(
            acacia_audio_portal_get_openness(ffi, Out::from(&mut openness)),
            StatusCode::Ok
        );
        assert!((openness - 0.5).abs() < f32::EPSILON);

        assert_eq!(acacia_audio_portal_set_openness(ffi, 1.5), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_portal_set_back_room(ffi, 1, "Hall".as_ptr(), 4),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_portal_validate(ffi), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}
