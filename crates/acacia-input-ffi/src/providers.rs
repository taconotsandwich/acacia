use super::names::name;
use super::provider_session::{PanelCallback, Session, SessionState};
use super::provider_state::{ManagedDevice, Metadata, Providers, Shared, Stream, lock};
use crate::ffi_types::FfiInputProviderRumble;
use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_input::engine::InputState;
use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider, PlatformUserId};
use acacia_input::{InputControlBindingKind, InputDeviceId, InputValueKind};
use acacia_scripting_core::ffi::access::{read_resource, write_world};
use acacia_scripting_core::{StatusCode, report};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static NEXT_CONTEXT: AtomicU64 = AtomicU64::new(1);
// Descend below the two reserved play-injection devices; platform devices
// use their own stable identities. Never recycle a managed device identity.
static NEXT_DEVICE: AtomicU32 = AtomicU32::new(u32::MAX - 2);

pub(super) fn stream(context: u64, device: u32) -> Option<Shared> {
    read_resource::<Providers, _>(|providers| providers.contexts.get(&context)?.devices.get(&device).cloned())
        .ok()
        .flatten()
}

/// Whether managed code holds an open provider context, so a provider poll has
/// someone to run.
pub(crate) fn has_open_provider_contexts(world: &acacia_ecs::world::World) -> bool {
    world
        .get_resource::<Providers>()
        .is_some_and(|providers| !providers.contexts.is_empty())
}

/// Opens a provider context. A `panel` callback opens the binding panel for a
/// user of this context; it is called only while the context is open and
/// outside world borrows.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_provider_create(resolution: u8, panel: Option<PanelCallback>) -> u64 {
    acacia_ffi_abi::guard(|| {
        let resolution = match resolution {
            0 => acacia_input::InputResolution::Bindings,
            #[cfg(feature = "input-maps")]
            1 => acacia_input::InputResolution::Actions,
            #[cfg(not(feature = "input-maps"))]
            1 => return crate::input_maps_unavailable(0),
            _ => return 0,
        };
        write_world(|world| {
            if world.get_resource::<acacia_input::Input>().is_none() {
                return 0;
            }
            if world.get_resource::<Providers>().is_none() {
                world.insert_resource(Providers::default());
            }
            let Ok(id) = NEXT_CONTEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1)) else {
                return 0;
            };
            world.resource_mut::<Providers>().contexts.insert(
                id,
                Session {
                    devices: HashMap::new(),
                    state: Arc::new(Mutex::new(SessionState {
                        resolution,
                        panel,
                        ..Default::default()
                    })),
                },
            );
            id
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_provider_close(context: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_world(|world| {
            let Some(mut providers) = world.get_resource_mut::<Providers>() else {
                return StatusCode::InvalidHandle;
            };
            let Some(session) = providers.contexts.remove(&context) else {
                return StatusCode::InvalidHandle;
            };

            {
                let mut state = lock(&session.state);
                state.closed = true;
                state.actions.clear();
                state.maps.clear();
                state.reported.clear();
            }
            let mut input = world.resource_mut::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of_mut(&mut input);
            for device in session.devices.keys() {
                input.providers.remove(InputDeviceId(*device));
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// # Safety
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
///
/// A negative `name_len`, or a null `name_ptr` with a nonzero `name_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_add_device(
    context: u64,
    layout_id: u32,
    name_ptr: *const u8,
    name_len: i32,
    platform_user: u64,
    out_device: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let display_name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out_device.is_null() {
            return report("out_device", ArgError::Null { len: None });
        }
        write_world(|world| {
            if !world
                .get_resource::<Providers>()
                .is_some_and(|p| p.contexts.contains_key(&context))
            {
                return StatusCode::InvalidHandle;
            }
            let session = world.resource::<Providers>().contexts[&context].state.clone();
            let mut input = world.resource_mut::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of_mut(&mut input);
            let Some(layout) = name(input, layout_id).and_then(|name| input.layouts().get(name)) else {
                return StatusCode::InvalidArgument;
            };
            let controls = layout
                .controls()
                .into_iter()
                .map(|resolved| {
                    let value = resolved.control.value.value_type();
                    let binding = match value {
                        InputValueKind::Button => InputControlBindingKind::Button,
                        InputValueKind::Axis => InputControlBindingKind::Axis,
                        InputValueKind::Vector2 => InputControlBindingKind::Vector2,
                        _ => InputControlBindingKind::None,
                    };
                    ControlInfo::typed(resolved.control.name.clone(), binding, value)
                })
                .collect();
            let layout_name = layout.name().to_owned();
            let device = loop {
                let Ok(id) = NEXT_DEVICE.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
                    id.checked_sub(1).filter(|id| *id > 1)
                }) else {
                    return StatusCode::InvalidHandle;
                };
                if !input.providers.devices().iter().any(|device| device.id.0 == id) {
                    break id;
                }
            };
            let shared = Arc::new(Mutex::new(Stream::default()));
            input.add_provider(Box::new(ManagedDevice {
                devices: vec![InputDeviceDescription {
                    id: InputDeviceId(device),
                    layout: layout_name.into(),
                    name: display_name.to_owned(),
                    platform_user: PlatformUserId::new(platform_user),
                    controls,
                }],
                stream: shared.clone(),
                metadata: Metadata::default(),
                session,
                context,
            }));

            world
                .resource_mut::<Providers>()
                .contexts
                .get_mut(&context)
                .expect("validated provider")
                .devices
                .insert(device, shared);
            out_device.write(device);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_provider_remove_device(context: u64, device: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_world(|world| {
            let Some(mut providers) = world.get_resource_mut::<Providers>() else {
                return StatusCode::InvalidHandle;
            };
            if providers
                .contexts
                .get_mut(&context)
                .and_then(|session| session.devices.remove(&device))
                .is_none()
            {
                return StatusCode::InvalidHandle;
            }

            InputState::of_mut(&mut world.resource_mut::<acacia_input::Input>())
                .providers
                .remove(InputDeviceId(device));
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_provider_take_rumble(
    context: u64,
    device: u32,
    out_rumble: Out<'_, FfiInputProviderRumble>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_rumble.is_null() {
            report("out_rumble", ArgError::Null { len: None });
            return 0;
        }
        let Some(shared) = stream(context, device) else {
            return 0;
        };
        let Some(rumble) = lock(&shared).rumbles.pop_front() else {
            return 0;
        };
        out_rumble.write(rumble);
        1
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_test_world_poll_providers() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let status = crate::write_input(|input| {
            input
                .poll_tick(1.0 / 60.0)
                .map_or(StatusCode::InvalidArgument, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError);
        if status == StatusCode::Ok {
            let _ = acacia_scripting_core::ffi::access::write_world(|world| {
                crate::common::publish_world_input_events(world);
            });
        }
        status
    })
}
