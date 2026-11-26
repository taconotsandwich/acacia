use core::mem::MaybeUninit;
use std::collections::BTreeMap;

use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::{StatusCode, ffi::access::write_world, handle_ids::alloc_handle};

use super::status_from_audio_error;
use acacia_audio_clock::BeatClock;
use acacia_audio_core::ffi::value;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_event::{
    AudioEvents, AudioLiveContext, AudioLiveSession, MAX_AUDIO_LIVE_REQUEST_BYTES,
};

#[derive(Default)]
struct LiveHandles(BTreeMap<u64, Entry>);
impl acacia_ecs::Resource for LiveHandles {}

enum Entry {
    Session {
        session: AudioLiveSession,
        response: Option<Vec<u8>>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Server(acacia_audio_event::AudioLiveUpdate),
}

fn with_entry<T>(
    id: u64,
    f: impl FnOnce(&mut Entry) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    write_world(|world| {
        let handles = world
            .get_resource_mut::<LiveHandles>()
            .ok_or_else(|| value::invalid("live-update registry not found"))?;
        f(handles
            .0
            .get_mut(&id)
            .ok_or_else(|| value::invalid("unknown live-update handle"))?)
    })
    .ok_or_else(|| value::invalid("audio world not found"))?
}

fn register(create: impl FnOnce() -> Result<Entry, StatusCode>) -> Result<u64, StatusCode> {
    write_world(|world| {
        if world.get_resource::<LiveHandles>().is_none() {
            world.insert_resource(LiveHandles::default());
        }
        let handles = world.resource_mut::<LiveHandles>();
        if handles.0.len() >= 8 {
            set_last_error("release live-update handles before creating more");
            return Err(StatusCode::PoolFull);
        }
        let entry = create()?;
        let id = alloc_handle();
        handles.0.insert(id, entry);
        Ok(id)
    })
    .ok_or_else(|| value::invalid("audio world not found"))?
}

fn dispatch<T>(
    id: u64,
    f: impl FnOnce(&mut Entry, &mut AudioLiveContext<'_>) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    write_world(|world| {
        let resources = world.resources();
        let mut handles = resources
            .borrow_mut::<LiveHandles>()
            .ok_or_else(|| value::invalid("live-update registry not found"))?;
        let entry = handles
            .0
            .get_mut(&id)
            .ok_or_else(|| value::invalid("unknown live-update handle"))?;
        let mut audio = resources
            .borrow_mut::<AudioState>()
            .ok_or_else(|| value::invalid("audio state not found"))?;
        let mut mixer = resources
            .borrow_mut::<AudioMixer>()
            .ok_or_else(|| value::invalid("audio mixer not found"))?;
        let mut events = resources.borrow_mut::<AudioEvents>();
        let mut beat = resources.borrow_mut::<BeatClock>();
        let input = resources.borrow::<acacia_audio_io::AudioInput>();
        let processors = resources.borrow::<acacia_audio_device::processor::AudioProcessors>();
        f(
            entry,
            &mut AudioLiveContext {
                audio: &mut audio,
                mixer: &mut mixer,
                events: events.as_deref_mut(),
                beat: beat.as_deref_mut(),
                input: input.as_deref(),
                processors: processors.as_deref(),
                capture: None,
            },
        )
    })
    .ok_or_else(|| value::invalid("audio world not found"))?
}

/// The live-update bytes a script passed as `arg`: nonempty and at most
/// `maximum` long.
fn input<'a>(
    arg: &'static str,
    bytes: Result<&'a [u8], ArgError>,
    maximum: usize,
) -> Result<&'a [u8], StatusCode> {
    match bytes {
        Ok(bytes) if !bytes.is_empty() && bytes.len() <= maximum => Ok(bytes),
        Ok(_) => Err(value::invalid("live-update input is empty or oversized")),
        Err(err) => Err(report(arg, err)),
    }
}

/// Copies `bytes` into `out` when they all fit, and returns their count.
fn copy(bytes: &[u8], out: &mut [MaybeUninit<u8>]) -> i32 {
    abi::copy_exact(out, bytes).required as i32
}

/// # Safety
/// Token must contain length readable bytes; out must hold one writable handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_live_session_create(
    token: *const u8,
    length: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let result = (|| {
        // SAFETY: the caller passes `token` as readable for `length` bytes, as
        // this export's contract states.
        let bytes = input("token", unsafe { abi::slice(token, length) }, 256)?;
        let token = std::str::from_utf8(bytes).map_err(|_| value::invalid("token is not UTF-8"))?;
        register(|| {
            Ok(Entry::Session {
                session: AudioLiveSession::new(token.into()).map_err(status_from_audio_error)?,
                response: None,
            })
        })
    })();
    value::write(out, result)
}

/// Apply one request and retain its response until the next request or release.
/// Reading/resizing the response never executes the request again. A failed
/// process clears the previous response so callers cannot mistake it for success.
/// # Safety
/// Data must contain length readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_live_session_process(
    id: u64,
    data: *const u8,
    length: u32,
) -> StatusCode {
    // SAFETY: the caller passes `data` as readable for `length` bytes, as this
    // export's contract states.
    let bytes = unsafe { abi::slice(data, length) };
    if let Err(status) = with_entry(id, |entry| match entry {
        Entry::Session { response, .. } => {
            *response = None;
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        _ => Err(value::invalid("handle is not a live-update session")),
    }) {
        return status;
    }
    let result = dispatch(id, |entry, context| {
        let (session, response) = match entry {
            Entry::Session { session, response } => (session, response),
            #[cfg(not(target_arch = "wasm32"))]
            _ => return Err(value::invalid("handle is not a live-update session")),
        };
        let bytes = input("data", bytes, MAX_AUDIO_LIVE_REQUEST_BYTES)?;
        *response = Some(
            session
                .process(bytes, context)
                .map_err(status_from_audio_error)?,
        );
        Ok(())
    });
    result.err().unwrap_or(StatusCode::Ok)
}

/// Return retained response length, or -1. Undersized outputs are untouched.
/// # Safety
/// A nonnull output must hold capacity writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_live_session_read(
    id: u64,
    out: *mut u8,
    capacity: u32,
) -> i32 {
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // bytes, as this export's contract states.
    let out = match unsafe { abi::query_out_slice(out, capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out", err);
            return -1;
        }
    };
    with_entry(id, |entry| match entry {
        Entry::Session {
            response: Some(bytes),
            ..
        } => Ok(copy(bytes, out)),
        _ => Err(value::invalid("session has no live-update response")),
    })
    .unwrap_or(-1)
}

/// Release either kind of handle. Dropping the owning world also closes all
/// listeners/clients and releases sessions and their retained responses.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_live_release(id: u64) -> StatusCode {
    write_world(|world| {
        world
            .get_resource_mut::<LiveHandles>()
            .and_then(|handles| handles.0.remove(&id))
            .map(|_| StatusCode::Ok)
            .unwrap_or_else(|| value::invalid("unknown live-update handle"))
    })
    .unwrap_or_else(|| value::invalid("audio world not found"))
}

/// Bind an opt-in TCP server from UTF-8 JSON AudioLiveUpdateOptions.
/// # Safety
/// Data must contain length readable bytes; out must hold one writable handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_live_bind(
    data: *const u8,
    length: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    #[cfg(not(target_arch = "wasm32"))]
    let result = (|| {
        // SAFETY: the caller passes `data` as readable for `length` bytes, as
        // this export's contract states.
        let bytes = input("data", unsafe { abi::slice(data, length) }, 4096)?;
        let options = serde_json::from_slice(bytes)
            .map_err(|_| value::invalid("invalid live-update options"))?;
        register(|| {
            acacia_audio_event::AudioLiveUpdate::bind(options)
                .map(Entry::Server)
                .map_err(status_from_audio_error)
        })
    })();
    #[cfg(target_arch = "wasm32")]
    let result: Result<u64, StatusCode> = {
        let _ = (data, length);
        Err(value::invalid(
            "TCP live update is unavailable on web; use a message session",
        ))
    };
    value::write(out, result)
}

/// Poll on the control thread. No background thread is created.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_live_poll(id: u64) -> StatusCode {
    dispatch::<()>(id, |entry, context| {
        #[cfg(not(target_arch = "wasm32"))]
        if let Entry::Server(server) = entry {
            return server
                .poll(context)
                .map(|_| ())
                .map_err(status_from_audio_error);
        }
        let _ = (entry, context);
        Err(value::invalid("handle is not a TCP live-update server"))
    })
    .err()
    .unwrap_or(StatusCode::Ok)
}

/// Return UTF-8 JSON status length, or -1. This does not poll or dispatch edits.
/// # Safety
/// A nonnull output must hold capacity writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_live_status(id: u64, out: *mut u8, capacity: u32) -> i32 {
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // bytes, as this export's contract states.
    let out = match unsafe { abi::query_out_slice(out, capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out", err);
            return -1;
        }
    };
    with_entry(id, |entry| {
        #[cfg(not(target_arch = "wasm32"))]
        if let Entry::Server(server) = entry {
            let bytes = acacia_audio_event::inspection::encode_json(&server.status())
                .map_err(status_from_audio_error)?;
            return Ok(copy(&bytes, out));
        }
        let _ = (entry, out);
        Err(value::invalid("handle is not a TCP live-update server"))
    })
    .unwrap_or(-1)
}
