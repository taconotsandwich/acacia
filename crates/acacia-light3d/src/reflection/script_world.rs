//! The `ReflectionProbe` calls of a Rust script that reach the world through
//! the script context.
//!
//! A declared script declares `call_write(ReflectionProbe)` to call
//! [`ReflectionProbe::request_capture`]: [`CallAccess`] claims read access to
//! [`ReflectionProbe`] and write access to [`ReflectionProbeRequests`].

use acacia_core::Entity;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use super::{ReflectionProbe, ReflectionProbeRequests};
use crate::engine;
use crate::error::Light3DError;

impl CallAccess for ReflectionProbe {
    const READ: &'static [LayoutClaim] = &[layout_claim::<ReflectionProbe>(
        "ReflectionProbe",
        CLAIM_AXIS_COMPONENT_READ,
    )];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<ReflectionProbeRequests>(
        "ReflectionProbeRequests",
        CLAIM_AXIS_RESOURCE_WRITE,
    )];
}

impl ReflectionProbe {
    /// Request a complete realtime capture for `entity`, coalescing repeated
    /// requests. Refuses a probe whose mode is not `Realtime` with
    /// [`Light3DError::NotRealtimeProbe`] and an entity without a
    /// [`ReflectionProbe`] with [`Light3DError::MissingReflectionProbe`].
    pub fn request_capture(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), Light3DError> {
        let probe = ctx.get_on::<Self>(entity);
        engine::check_reflection_probe_capture(probe.as_deref())?;
        drop(probe);
        let mut requests = ctx
            .resource_mut::<ReflectionProbeRequests>()
            .ok_or(Light3DError::MissingReflectionProbeRequests)?;
        if !requests.contains(entity) {
            engine::enqueue_reflection_probe_capture(&mut requests, entity);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/reflection/script_world.rs"]
mod tests;
