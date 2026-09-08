use acacia_acceptance_native_script_probe as probe;
use acacia_script_rs::{NativeScriptRegistry, ScriptTypeId};

const MAX_TRACE_EVENTS: usize = 32;

pub(in crate::scenario) const PROBE_SCRIPT_NAME: &str =
    "acacia_acceptance_native_script_probe::LifecycleProbe";
pub(in crate::scenario) const TRACE_ATTACH: u8 = 1;
pub(in crate::scenario) const TRACE_UPDATE_1: u8 = 2;
pub(in crate::scenario) const TRACE_UPDATE_2: u8 = 3;
pub(in crate::scenario) const TRACE_DESTROY: u8 = 4;

/// Drop everything the probe recorded for an earlier run.
///
/// The probe is linked into this binary, so its trace is one process-global
/// buffer: every scenario that reads it clears it first.
pub(in crate::scenario) fn reset() {
    probe::reset();
}

/// Read the probe's trace, refusing a run that recorded more events than the
/// reviewed lifecycle can produce.
pub(in crate::scenario) fn trace() -> Result<Vec<u8>, String> {
    let len = probe::trace_len();
    if len > MAX_TRACE_EVENTS {
        return Err(format!(
            "native-script probe published {len} events beyond the {MAX_TRACE_EVENTS}-event bound"
        ));
    }
    Ok((0..len).map(probe::trace_event).collect())
}

/// Register the `#[script]` types linked into this binary, the probe among them.
///
/// The probe is an ordinary library crate now, so its records reach the registry
/// through the linkme slice this image carries rather than through a dlopened
/// manifest. An empty slice would leave the registry silently empty, so the
/// probe's own type is confirmed present before the caller can rely on it.
pub(in crate::scenario) fn register_probe_scripts(
    registry: &mut NativeScriptRegistry,
) -> Result<(), String> {
    registry
        .register_linked(None)
        .map_err(|error| format!("register linked native scripts: {error}"))?;
    if registry
        .get(ScriptTypeId::from_name(PROBE_SCRIPT_NAME))
        .is_none()
    {
        return Err(format!(
            "linked script records did not carry `{PROBE_SCRIPT_NAME}`"
        ));
    }
    Ok(())
}

pub(in crate::scenario) fn trace_projection(events: &[u8]) -> String {
    events
        .iter()
        .map(|event| match *event {
            TRACE_ATTACH => "Attach".to_owned(),
            TRACE_UPDATE_1 => "Update(1)".to_owned(),
            TRACE_UPDATE_2 => "Update(2)".to_owned(),
            TRACE_DESTROY => "Destroy".to_owned(),
            other => format!("Unknown({other})"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
