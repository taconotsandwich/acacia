//! The game syncs a script drives on `Audio`: game objects with parameters of
//! their own, state groups, and the bindings of buses to parameters.

use acacia_audio_core::{AudioError, AudioOwnerId};
use acacia_audio_device::Audio;
use acacia_script_host::ctx::ScriptCtx;

use super::AudioEvents;
use super::script_audio::missing_events;
use super::script_instance::AudioEventInstance;

/// Game objects, state groups and bus bindings on [`Audio`], the twins of the
/// C# `Audio` members of the same names.
///
/// Declared-access scripts declare `call_read(AudioEventInstance)` for the
/// calls that read, and `call_write(AudioEventInstance)` for the rest.
pub trait AudioSyncScriptExt: crate::engine::Sealed {
    /// Register a game object. Refused once the owner budget is reached.
    fn register_owner(ctx: &mut ScriptCtx<'_>) -> Result<AudioOwnerId, AudioError>;

    /// Release a game object. Its playing instances fall back to the global
    /// value.
    fn release_owner(ctx: &mut ScriptCtx<'_>, owner: AudioOwnerId) -> Result<(), AudioError>;

    /// Whether `owner` is registered.
    fn is_owner_live(ctx: &ScriptCtx<'_>, owner: AudioOwnerId) -> Result<bool, AudioError>;

    /// How many game objects may be registered at once.
    fn set_owner_budget(ctx: &mut ScriptCtx<'_>, budget: u32) -> Result<(), AudioError>;

    /// Make `owner` the game object whose parameters `instance` reads.
    fn set_event_owner(
        ctx: &mut ScriptCtx<'_>,
        instance: AudioEventInstance,
        owner: AudioOwnerId,
    ) -> Result<(), AudioError>;

    /// Set a parameter for the events of one game object.
    fn set_owner_parameter(
        ctx: &mut ScriptCtx<'_>,
        owner: AudioOwnerId,
        name: &str,
        value: f32,
    ) -> Result<(), AudioError>;

    /// The value of a parameter for the events of one game object.
    fn get_owner_parameter(ctx: &ScriptCtx<'_>, owner: AudioOwnerId, name: &str) -> Result<f32, AudioError>;

    /// Give up a game object's own value: its events read the global one again.
    fn clear_owner_parameter(ctx: &mut ScriptCtx<'_>, owner: AudioOwnerId, name: &str) -> Result<(), AudioError>;

    /// Register a state group from its JSON form. A known name replaces its
    /// definition.
    fn register_state_group(ctx: &mut ScriptCtx<'_>, json: &str) -> Result<(), AudioError>;

    /// Forget a state group. Its snapshot fades out over the default transition.
    fn unregister_state_group(ctx: &mut ScriptCtx<'_>, group: &str) -> Result<(), AudioError>;

    /// Ask for a state. The next game sync tick moves the mix there once its
    /// snapshot has loaded.
    fn set_state(ctx: &mut ScriptCtx<'_>, group: &str, state: &str) -> Result<(), AudioError>;

    /// The state the game last asked for.
    fn get_state(ctx: &ScriptCtx<'_>, group: &str) -> Result<String, AudioError>;

    /// Why a group cannot reach its requested state, or an empty string.
    fn get_state_error(ctx: &ScriptCtx<'_>, group: &str) -> Result<String, AudioError>;

    /// Replace the project table of bus bindings from its JSON form.
    fn set_bus_bindings(ctx: &mut ScriptCtx<'_>, json: &str) -> Result<(), AudioError>;

    /// Why a bus binding cannot reach its target, or an empty string.
    fn get_bus_binding_error(ctx: &ScriptCtx<'_>, index: u32) -> Result<String, AudioError>;

    /// Why a bus meter cannot read its bus, or an empty string.
    fn get_bus_meter_error(ctx: &ScriptCtx<'_>, index: u32) -> Result<String, AudioError>;
}

fn unknown(message: &str) -> AudioError {
    AudioError::InvalidEvent(message.into())
}

fn document<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, AudioError> {
    serde_json::from_str(json).map_err(|error| AudioError::InvalidEvent(error.to_string()))
}

fn read<R>(ctx: &ScriptCtx<'_>, read: impl FnOnce(&AudioEvents) -> Result<R, AudioError>) -> Result<R, AudioError> {
    let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
    read(&events)
}

fn write<R>(
    ctx: &mut ScriptCtx<'_>,
    write: impl FnOnce(&mut AudioEvents) -> Result<R, AudioError>,
) -> Result<R, AudioError> {
    let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
    write(&mut events)
}

impl AudioSyncScriptExt for Audio {
    fn register_owner(ctx: &mut ScriptCtx<'_>) -> Result<AudioOwnerId, AudioError> {
        write(ctx, |events| events.register_audio_owner())
    }

    fn release_owner(ctx: &mut ScriptCtx<'_>, owner: AudioOwnerId) -> Result<(), AudioError> {
        write(ctx, |events| events.release_audio_owner(owner))
    }

    fn is_owner_live(ctx: &ScriptCtx<'_>, owner: AudioOwnerId) -> Result<bool, AudioError> {
        read(ctx, |events| Ok(events.audio_owner_live(owner)))
    }

    fn set_owner_budget(ctx: &mut ScriptCtx<'_>, budget: u32) -> Result<(), AudioError> {
        write(ctx, |events| events.set_audio_owner_budget(budget as usize))
    }

    fn set_event_owner(
        ctx: &mut ScriptCtx<'_>,
        instance: AudioEventInstance,
        owner: AudioOwnerId,
    ) -> Result<(), AudioError> {
        write(ctx, |events| {
            let id = instance.id_in(events)?;
            events.set_audio_owner(id, owner)
        })
    }

    fn set_owner_parameter(
        ctx: &mut ScriptCtx<'_>,
        owner: AudioOwnerId,
        name: &str,
        value: f32,
    ) -> Result<(), AudioError> {
        write(ctx, |events| events.set_owner_parameter(owner, name, value))
    }

    fn get_owner_parameter(ctx: &ScriptCtx<'_>, owner: AudioOwnerId, name: &str) -> Result<f32, AudioError> {
        read(ctx, |events| {
            events
                .owner_parameter(owner, name)
                .ok_or_else(|| unknown("unknown owner parameter"))
        })
    }

    fn clear_owner_parameter(ctx: &mut ScriptCtx<'_>, owner: AudioOwnerId, name: &str) -> Result<(), AudioError> {
        write(ctx, |events| events.clear_owner_parameter(owner, name))
    }

    fn register_state_group(ctx: &mut ScriptCtx<'_>, json: &str) -> Result<(), AudioError> {
        write(ctx, |events| events.register_audio_state_group(document(json)?))
    }

    fn unregister_state_group(ctx: &mut ScriptCtx<'_>, group: &str) -> Result<(), AudioError> {
        write(ctx, |events| events.unregister_audio_state_group(group))
    }

    fn set_state(ctx: &mut ScriptCtx<'_>, group: &str, state: &str) -> Result<(), AudioError> {
        write(ctx, |events| events.set_audio_state(group, state))
    }

    fn get_state(ctx: &ScriptCtx<'_>, group: &str) -> Result<String, AudioError> {
        read(ctx, |events| {
            events
                .audio_state(group)
                .map(str::to_owned)
                .ok_or_else(|| unknown("unknown audio state group"))
        })
    }

    fn get_state_error(ctx: &ScriptCtx<'_>, group: &str) -> Result<String, AudioError> {
        read(ctx, |events| {
            if events.audio_state(group).is_none() {
                return Err(unknown("unknown audio state group"));
            }
            Ok(events.audio_state_error(group).unwrap_or_default().to_owned())
        })
    }

    fn set_bus_bindings(ctx: &mut ScriptCtx<'_>, json: &str) -> Result<(), AudioError> {
        write(ctx, |events| events.set_audio_bus_bindings(document(json)?))
    }

    fn get_bus_binding_error(ctx: &ScriptCtx<'_>, index: u32) -> Result<String, AudioError> {
        read(ctx, |events| {
            events
                .audio_bus_binding_error(index as usize)
                .map(|error| error.unwrap_or_default().to_owned())
                .ok_or_else(|| unknown("unknown bus binding"))
        })
    }

    fn get_bus_meter_error(ctx: &ScriptCtx<'_>, index: u32) -> Result<String, AudioError> {
        read(ctx, |events| {
            events
                .audio_bus_meter_error(index as usize)
                .map(|error| error.unwrap_or_default().to_owned())
                .ok_or_else(|| unknown("unknown bus meter"))
        })
    }
}
