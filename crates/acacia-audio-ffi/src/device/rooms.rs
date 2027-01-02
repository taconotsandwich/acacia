use crate::value::status_from_audio_error;
use acacia_audio_core::AudioError;
use acacia_audio_spatial::{AudioPortal, AudioRoom};
use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

#[derive(Clone, Copy)]
enum RoomField {
    Name,
    RoomTone,
    RoomToneVolume,
    WallMaterial,
}

impl RoomField {
    const fn key(self) -> &'static str {
        match self {
            Self::Name => "acacia.audio_room.name",
            Self::RoomTone => "acacia.audio_room.room_tone",
            Self::RoomToneVolume => "acacia.audio_room.room_tone_volume",
            Self::WallMaterial => "acacia.audio_room.wall_material",
        }
    }
}

#[derive(Clone, Copy)]
enum PortalField {
    Name,
    FrontRoom,
    BackRoom,
    Openness,
}

impl PortalField {
    const fn key(self) -> &'static str {
        match self {
            Self::Name => "acacia.audio_portal.name",
            Self::FrontRoom => "acacia.audio_portal.front_room",
            Self::BackRoom => "acacia.audio_portal.back_room",
            Self::Openness => "acacia.audio_portal.openness",
        }
    }
}

fn require_component<'a, T: acacia_ecs::Component>(
    world: &'a acacia_ecs::World,
    e: Entity,
    name: &str,
) -> Result<impl std::ops::Deref<Target = T> + 'a, StatusCode> {
    if !world.is_alive(e) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    world.get_component::<T>(e).ok_or_else(|| {
        set_last_error(&format!("entity does not have {name} component"));
        StatusCode::ComponentNotFound
    })
}

fn write_string_to_out(value: &str, out_buf: *mut u8, capacity: i32, out_len: Out<'_, i32>) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    let Ok(len) = i32::try_from(value.len()) else {
        set_last_error("audio string exceeds ABI length limit");
        return StatusCode::InvalidArgument;
    };
    out_len.write(len);
    if out_buf.is_null() && capacity == 0 {
        return StatusCode::Ok;
    }
    // SAFETY: Caller provides null or writable `out_buf` for `capacity` bytes.
    let slice = match unsafe { query_out_slice(out_buf, capacity) } {
        Ok(slice) => slice,
        Err(err) => return report("out_buf", err),
    };
    if !copy_exact(slice, value.as_bytes()).is_complete() {
        set_last_error("output buffer capacity is too small");
        return StatusCode::InvalidArgument;
    }
    StatusCode::Ok
}

fn read_utf8_arg(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
    // SAFETY: Caller provides readable UTF-8 bytes at `ptr` for `len` bytes.
    match unsafe { utf8(ptr, len) } {
        Ok(text) => Ok(text.to_owned()),
        Err(err) => Err(report("value", err)),
    }
}

struct OutString<'a> {
    buf: *mut u8,
    capacity: i32,
    len: Out<'a, i32>,
}

fn read_opt_utf8_arg(has: u8, ptr: *const u8, len: i32) -> Result<Option<String>, StatusCode> {
    if has == 0 {
        return Ok(None);
    }
    read_utf8_arg(ptr, len).map(Some)
}

fn get_string<T: acacia_ecs::Component>(
    entity: FfiEntity,
    comp_name: &'static str,
    key: &'static str,
    read_field: impl FnOnce(&T) -> &str,
    out_buf: *mut u8,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    let e = Entity::from(entity);
    with_world(|world| {
        let comp = match require_component::<T>(world, e, comp_name) {
            Ok(c) => c,
            Err(status) => return status,
        };
        if script_commands::is_deferred()
            && let Some(pending) = script_commands::overlay_get_value::<String>(e, key)
        {
            return write_string_to_out(&pending, out_buf, capacity, out_len);
        }
        write_string_to_out(read_field(&*comp), out_buf, capacity, out_len)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn get_opt_string<T: acacia_ecs::Component>(
    entity: FfiEntity,
    comp_name: &'static str,
    key: &'static str,
    read_field: impl FnOnce(&T) -> Option<&str>,
    out_has: Out<'_, u8>,
    out: OutString<'_>,
) -> StatusCode {
    if out_has.is_null() {
        return report("out_has", ArgError::Null { len: None });
    }
    if out.len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    let e = Entity::from(entity);
    with_world(|world| {
        let comp = match require_component::<T>(world, e, comp_name) {
            Ok(c) => c,
            Err(status) => return status,
        };
        let value_owned = if script_commands::is_deferred() {
            script_commands::overlay_get_value::<Option<String>>(e, key)
        } else {
            None
        };
        let value_ref = match &value_owned {
            Some(opt) => opt.as_deref(),
            None => read_field(&*comp),
        };
        match value_ref {
            Some(text) => {
                out_has.write(1);
                write_string_to_out(text, out.buf, out.capacity, out.len)
            }
            None => {
                out_has.write(0);
                out.len.write(0);
                StatusCode::Ok
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn set_value<T: acacia_ecs::Component + Clone, V: Clone + Send + Sync + 'static>(
    entity: FfiEntity,
    comp_name: &'static str,
    key: &'static str,
    value: V,
    apply: impl Fn(&mut T, V) -> Result<(), AudioError> + Send + Sync + 'static,
) -> StatusCode {
    let e = Entity::from(entity);
    let status = if script_commands::is_deferred() {
        with_world(|world| {
            let mut checked = match require_component::<T>(world, e, comp_name) {
                Ok(comp) => comp.clone(),
                Err(status) => return status,
            };
            if let Err(error) = apply(&mut checked, value.clone()) {
                return status_from_audio_error(error);
            }
            script_commands::overlay_record_value(e, key, value.clone());
            script_commands::push_world_command(move |world| {
                if let Some(mut comp) = world.get_component_mut::<T>(e) {
                    let _checked = apply(&mut comp, value);
                }
            });
            StatusCode::Ok
        })
    } else {
        with_world_mut(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(mut comp) = world.get_component_mut::<T>(e) {
                apply(&mut comp, value).map_or_else(status_from_audio_error, |()| StatusCode::Ok)
            } else {
                set_last_error(&format!("entity does not have {comp_name} component"));
                StatusCode::ComponentNotFound
            }
        })
    };
    status.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn get_f32<T: acacia_ecs::Component>(
    entity: FfiEntity,
    comp_name: &'static str,
    key: &'static str,
    read_field: impl FnOnce(&T) -> f32,
    out: Out<'_, f32>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let e = Entity::from(entity);
    with_world(|world| {
        let comp = match require_component::<T>(world, e, comp_name) {
            Ok(c) => c,
            Err(status) => return status,
        };
        let value = if script_commands::is_deferred() {
            script_commands::overlay_get_value::<f32>(e, key).unwrap_or_else(|| read_field(&*comp))
        } else {
            read_field(&*comp)
        };
        out.write(value);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_get_name(
    entity: FfiEntity,
    out_buf: *mut u8,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_string::<AudioRoom>(
            entity,
            "AudioRoom",
            RoomField::Name.key(),
            |r| r.name(),
            out_buf,
            capacity,
            out_len,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_set_name(entity: FfiEntity, ptr: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let text = match read_utf8_arg(ptr, len) {
            Ok(text) => text,
            Err(status) => return status,
        };
        set_value::<AudioRoom, _>(entity, "AudioRoom", RoomField::Name.key(), text, |r, v| r.set_name(v))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_get_room_tone(
    entity: FfiEntity,
    out_has: Out<'_, u8>,
    out_buf: *mut u8,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_opt_string::<AudioRoom>(
            entity,
            "AudioRoom",
            RoomField::RoomTone.key(),
            |r| r.room_tone(),
            out_has,
            OutString {
                buf: out_buf,
                capacity,
                len: out_len,
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_set_room_tone(entity: FfiEntity, has: u8, ptr: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let text = match read_opt_utf8_arg(has, ptr, len) {
            Ok(text) => text,
            Err(status) => return status,
        };
        set_value::<AudioRoom, _>(entity, "AudioRoom", RoomField::RoomTone.key(), text, |r, v| {
            r.set_room_tone(v)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_get_room_tone_volume(entity: FfiEntity, out_volume: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_f32::<AudioRoom>(
            entity,
            "AudioRoom",
            RoomField::RoomToneVolume.key(),
            |r| r.room_tone_volume(),
            out_volume,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_set_room_tone_volume(entity: FfiEntity, volume: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_value::<AudioRoom, _>(entity, "AudioRoom", RoomField::RoomToneVolume.key(), volume, |r, v| {
            r.set_room_tone_volume(v)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_get_wall_material(
    entity: FfiEntity,
    out_has: Out<'_, u8>,
    out_buf: *mut u8,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_opt_string::<AudioRoom>(
            entity,
            "AudioRoom",
            RoomField::WallMaterial.key(),
            |r| r.wall_material(),
            out_has,
            OutString {
                buf: out_buf,
                capacity,
                len: out_len,
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_set_wall_material(
    entity: FfiEntity,
    has: u8,
    ptr: *const u8,
    len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let text = match read_opt_utf8_arg(has, ptr, len) {
            Ok(text) => text,
            Err(status) => return status,
        };
        set_value::<AudioRoom, _>(entity, "AudioRoom", RoomField::WallMaterial.key(), text, |r, v| {
            r.set_wall_material(v)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_room_validate(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let e = Entity::from(entity);
        with_world(|world| {
            let comp = match require_component::<AudioRoom>(world, e, "AudioRoom") {
                Ok(c) => c,
                Err(status) => return status,
            };
            let mut room = comp.clone();
            let result = (|| {
                if script_commands::is_deferred() {
                    if let Some(v) = script_commands::overlay_get_value::<String>(e, RoomField::Name.key()) {
                        room.set_name(v)?;
                    }
                    if let Some(v) = script_commands::overlay_get_value::<Option<String>>(e, RoomField::RoomTone.key())
                    {
                        room.set_room_tone(v)?;
                    }
                    if let Some(v) = script_commands::overlay_get_value::<f32>(e, RoomField::RoomToneVolume.key()) {
                        room.set_room_tone_volume(v)?;
                    }
                    if let Some(v) =
                        script_commands::overlay_get_value::<Option<String>>(e, RoomField::WallMaterial.key())
                    {
                        room.set_wall_material(v)?;
                    }
                }
                room.validate()
            })();
            result.map_or_else(status_from_audio_error, |()| StatusCode::Ok)
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_get_name(
    entity: FfiEntity,
    out_buf: *mut u8,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_string::<AudioPortal>(
            entity,
            "AudioPortal",
            PortalField::Name.key(),
            |p| p.name(),
            out_buf,
            capacity,
            out_len,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_set_name(entity: FfiEntity, ptr: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let text = match read_utf8_arg(ptr, len) {
            Ok(text) => text,
            Err(status) => return status,
        };
        set_value::<AudioPortal, _>(entity, "AudioPortal", PortalField::Name.key(), text, |p, v| {
            p.set_name(v)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_get_front_room(
    entity: FfiEntity,
    out_has: Out<'_, u8>,
    out_buf: *mut u8,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_opt_string::<AudioPortal>(
            entity,
            "AudioPortal",
            PortalField::FrontRoom.key(),
            |p| p.front_room(),
            out_has,
            OutString {
                buf: out_buf,
                capacity,
                len: out_len,
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_set_front_room(
    entity: FfiEntity,
    has: u8,
    ptr: *const u8,
    len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let text = match read_opt_utf8_arg(has, ptr, len) {
            Ok(text) => text,
            Err(status) => return status,
        };
        set_value::<AudioPortal, _>(entity, "AudioPortal", PortalField::FrontRoom.key(), text, |p, v| {
            p.set_front_room(v)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_get_back_room(
    entity: FfiEntity,
    out_has: Out<'_, u8>,
    out_buf: *mut u8,
    capacity: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_opt_string::<AudioPortal>(
            entity,
            "AudioPortal",
            PortalField::BackRoom.key(),
            |p| p.back_room(),
            out_has,
            OutString {
                buf: out_buf,
                capacity,
                len: out_len,
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_set_back_room(
    entity: FfiEntity,
    has: u8,
    ptr: *const u8,
    len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let text = match read_opt_utf8_arg(has, ptr, len) {
            Ok(text) => text,
            Err(status) => return status,
        };
        set_value::<AudioPortal, _>(entity, "AudioPortal", PortalField::BackRoom.key(), text, |p, v| {
            p.set_back_room(v)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_get_openness(entity: FfiEntity, out_openness: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        get_f32::<AudioPortal>(
            entity,
            "AudioPortal",
            PortalField::Openness.key(),
            |p| p.openness(),
            out_openness,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_set_openness(entity: FfiEntity, openness: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_value::<AudioPortal, _>(entity, "AudioPortal", PortalField::Openness.key(), openness, |p, v| {
            p.set_openness(v)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_portal_validate(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let e = Entity::from(entity);
        with_world(|world| {
            let comp = match require_component::<AudioPortal>(world, e, "AudioPortal") {
                Ok(c) => c,
                Err(status) => return status,
            };
            let mut portal = comp.clone();
            let result = (|| {
                if script_commands::is_deferred() {
                    if let Some(v) = script_commands::overlay_get_value::<String>(e, PortalField::Name.key()) {
                        portal.set_name(v)?;
                    }
                    if let Some(v) =
                        script_commands::overlay_get_value::<Option<String>>(e, PortalField::FrontRoom.key())
                    {
                        portal.set_front_room(v)?;
                    }
                    if let Some(v) =
                        script_commands::overlay_get_value::<Option<String>>(e, PortalField::BackRoom.key())
                    {
                        portal.set_back_room(v)?;
                    }
                    if let Some(v) = script_commands::overlay_get_value::<f32>(e, PortalField::Openness.key()) {
                        portal.set_openness(v)?;
                    }
                }
                portal.validate()
            })();
            result.map_or_else(status_from_audio_error, |()| StatusCode::Ok)
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
