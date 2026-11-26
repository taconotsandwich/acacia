use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

/// The `backend` code of a `CpuParticleSystem3D`.
pub(super) const CPU: u8 = 1;
/// The `backend` code of a `GpuParticleSystem3D`.
pub(super) const GPU: u8 = 2;

/// Run `$body` against the CPU particle system on `$entity`, through
/// `$access` (`read_component_or_report` or `write_component_or_report`),
/// and return its status. A GPU backend is reported, since a GPU system's
/// particles stay on the device.
macro_rules! with_cpu_particle_system {
    ($access:ident, $entity:expr, $backend:expr, |$system:ident| $body:expr) => {{
        let entity = acacia_core::Entity::from($entity);
        let backend: u8 = $backend;
        match backend {
            $crate::particle_system::access::CPU => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::CpuParticleSystem3D, _>(
                    entity,
                    "entity has no CpuParticleSystem3D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            $crate::particle_system::access::GPU => {
                $crate::particle_system::access::particles_on_device()
            }
            _ => $crate::particle_system::access::unknown_backend(),
        }
    }};
}
pub(super) use with_cpu_particle_system;

/// [`with_cpu_particle_system`] for either backend. The body is expanded once
/// per system, so it may call any method they share.
macro_rules! with_particle_system {
    ($access:ident, $entity:expr, $backend:expr, |$system:ident| $body:expr) => {{
        let entity = acacia_core::Entity::from($entity);
        let backend: u8 = $backend;
        match backend {
            $crate::particle_system::access::CPU => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::CpuParticleSystem3D, _>(
                    entity,
                    "entity has no CpuParticleSystem3D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            $crate::particle_system::access::GPU => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::GpuParticleSystem3D, _>(
                    entity,
                    "entity has no GpuParticleSystem3D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            _ => $crate::particle_system::access::unknown_backend(),
        }
    }};
}
pub(super) use with_particle_system;

/// The status of a particle access call naming the GPU backend.
pub(crate) fn particles_on_device() -> StatusCode {
    set_last_error("a GPU particle system keeps its particles on the device");
    StatusCode::InvalidArgument
}

/// The status of a call naming no backend.
pub(crate) fn unknown_backend() -> StatusCode {
    set_last_error("backend must be 1 (CpuParticleSystem3D) or 2 (GpuParticleSystem3D)");
    StatusCode::InvalidArgument
}
