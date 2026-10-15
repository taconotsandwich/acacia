use super::WireTarget;
use crate::{TweenBindings, TweenError, TweenValueKind, bindings::ResolvedCallback};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bindings {
    targets: Vec<Target>,
    callbacks: Vec<Callback>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    name: String,
    kind: u8,
    target: WireTarget,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Callback {
    name: String,
    id: u64,
}

pub(crate) fn decode(
    bytes: &[u8],
    observer: u64,
    clip: &crate::TweenClip,
) -> Result<TweenBindings, TweenError> {
    if bytes.starts_with(b"ATB1") {
        return super::binary_bindings::decode(bytes, observer, clip);
    }
    measure_stage!(Bindings);
    if bytes.is_empty() {
        return Ok(TweenBindings::new());
    }
    let wire: Bindings =
        serde_json::from_slice(bytes).map_err(|_| TweenError::InvalidComposition)?;
    if wire.targets.len() + wire.callbacks.len() > 65_536 {
        return Err(TweenError::InvalidComposition);
    }
    let mut bindings = TweenBindings::new();
    let mut ids = hashbrown::HashSet::new();
    ids.insert(observer);
    for target in wire.targets {
        name(&target.name)?;
        let kind = match target.kind {
            0 => TweenValueKind::Scalar,
            1 => TweenValueKind::Vector2,
            2 => TweenValueKind::Vector3,
            3 => TweenValueKind::Vector4,
            4 => TweenValueKind::Quaternion,
            5 => TweenValueKind::Color,
            _ => return Err(TweenError::TypeMismatch),
        };
        if let Some(id) = target.target.output_callback_id() {
            if id == 0 || !ids.insert(id) {
                return Err(TweenError::InvalidValue);
            }
        }
        let binding = target.target.decode()?;
        if !binding.is_concrete() {
            return Err(TweenError::MissingBinding);
        }
        if bindings
            .targets
            .insert(target.name.into(), (kind, binding))
            .is_some()
        {
            return Err(TweenError::InvalidComposition);
        }
    }
    for callback in wire.callbacks {
        name(&callback.name)?;
        if callback.id == 0 || !ids.insert(callback.id) {
            return Err(TweenError::InvalidValue);
        }
        if bindings
            .callbacks
            .insert(callback.name.into(), ResolvedCallback::Managed(callback.id))
            .is_some()
        {
            return Err(TweenError::InvalidComposition);
        }
    }
    Ok(bindings)
}

fn name(name: &str) -> Result<(), TweenError> {
    if name.trim().is_empty() || name.len() > 4096 {
        Err(TweenError::MissingBinding)
    } else {
        Ok(())
    }
}

// Successful FFI admission transfers all submitted callback registrations.
// Reject unused bindings instead of accepting IDs that no playback will release.
pub(crate) fn validate_usage(
    clip: &crate::TweenClip,
    bindings: &TweenBindings,
) -> Result<(), TweenError> {
    let prepared = clip.prepared()?;
    let targets = &prepared.target_names;
    let callbacks = &prepared.callback_names;
    if targets.len() != bindings.targets.len()
        || callbacks.len() != bindings.callbacks.len()
        || targets
            .iter()
            .any(|name| !bindings.targets.contains_key(name.as_ref()))
        || callbacks
            .iter()
            .any(|name| !bindings.callbacks.contains_key(name.as_ref()))
    {
        return Err(TweenError::MissingBinding);
    }
    Ok(())
}
