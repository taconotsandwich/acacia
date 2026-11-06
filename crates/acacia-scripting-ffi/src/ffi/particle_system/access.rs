use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

/// The `system_kind` code of a `CpuParticleSystem2D`.
pub(super) const CPU_2D: u8 = 1;
/// The `system_kind` code of a `CpuParticleSystem3D`.
pub(super) const CPU_3D: u8 = 2;
/// The `system_kind` code of a `GpuParticleSystem2D`.
pub(super) const GPU_2D: u8 = 3;
/// The `system_kind` code of a `GpuParticleSystem3D`.
pub(super) const GPU_3D: u8 = 4;

/// Run `$body` against the CPU particle system `$kind` names on `$entity`,
/// through `$access` (`read_component_or_report` or
/// `write_component_or_report`), and return its status. The body is expanded
/// once per CPU system, so it may call any method they share; a GPU code is
/// reported, since a GPU system's particles stay on the device.
macro_rules! with_cpu_particle_system {
    ($access:ident, $entity:expr_2021, $kind:expr_2021, |$system:ident| $body:expr_2021) => {{
        let entity = acacia_core::Entity::from($entity);
        let kind: u8 = $kind;
        match kind {
            #[cfg(feature = "acacia-particles3d")]
            $crate::ffi::particle_system::access::CPU_3D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::CpuParticleSystem3D, _>(
                    entity,
                    "entity has no CpuParticleSystem3D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            #[cfg(feature = "acacia-particles2d")]
            $crate::ffi::particle_system::access::CPU_2D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::CpuParticleSystem2D, _>(
                    entity,
                    "entity has no CpuParticleSystem2D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            #[cfg(feature = "acacia-particles3d")]
            $crate::ffi::particle_system::access::GPU_3D => {
                $crate::ffi::particle_system::access::particles_on_device()
            }
            #[cfg(feature = "acacia-particles2d")]
            $crate::ffi::particle_system::access::GPU_2D => {
                $crate::ffi::particle_system::access::particles_on_device()
            }
            other => $crate::ffi::particle_system::access::unsupported_system(other),
        }
    }};
}
pub(super) use with_cpu_particle_system;

/// [`with_cpu_particle_system`] for any of the four systems.
macro_rules! with_particle_system {
    ($access:ident, $entity:expr_2021, $kind:expr_2021, |$system:ident| $body:expr_2021) => {{
        let entity = acacia_core::Entity::from($entity);
        let kind: u8 = $kind;
        match kind {
            #[cfg(feature = "acacia-particles3d")]
            $crate::ffi::particle_system::access::CPU_3D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::CpuParticleSystem3D, _>(
                    entity,
                    "entity has no CpuParticleSystem3D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            #[cfg(feature = "acacia-particles3d")]
            $crate::ffi::particle_system::access::GPU_3D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::GpuParticleSystem3D, _>(
                    entity,
                    "entity has no GpuParticleSystem3D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            #[cfg(feature = "acacia-particles2d")]
            $crate::ffi::particle_system::access::CPU_2D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::CpuParticleSystem2D, _>(
                    entity,
                    "entity has no CpuParticleSystem2D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            #[cfg(feature = "acacia-particles2d")]
            $crate::ffi::particle_system::access::GPU_2D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::GpuParticleSystem2D, _>(
                    entity,
                    "entity has no GpuParticleSystem2D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            other => $crate::ffi::particle_system::access::unsupported_system(other),
        }
    }};
}
pub(super) use with_particle_system;

/// The status of a particle access call naming a GPU system.
pub(crate) fn particles_on_device() -> StatusCode {
    set_last_error("a GPU particle system keeps its particles on the device");
    StatusCode::InvalidArgument
}

/// The status of a call naming a system this build has none of, or no
/// system at all.
pub(crate) fn unsupported_system(kind: u8) -> StatusCode {
    match kind {
        CPU_2D | GPU_2D => {
            set_last_error("this build has no 2D particles");
            StatusCode::ComponentNotFound
        }
        CPU_3D | GPU_3D => {
            set_last_error("this build has no 3D particles");
            StatusCode::ComponentNotFound
        }
        _ => {
            set_last_error(
                "system_kind must be 1 (CpuParticleSystem2D), 2 (CpuParticleSystem3D), \
                 3 (GpuParticleSystem2D) or 4 (GpuParticleSystem3D)",
            );
            StatusCode::InvalidArgument
        }
    }
}

/// Report a null pointer argument.
pub(super) fn null_pointer() -> StatusCode {
    set_last_error("null pointer argument");
    StatusCode::InvalidArgument
}

/// A particle-system vector, as it crosses the boundary (a `Vec3`, of
/// which a 2D system uses `x` and `y`).
pub(super) trait FfiVector: Copy {
    fn from_ffi(value: glam::Vec3) -> Self;
    fn to_ffi(self) -> glam::Vec3;
}

impl FfiVector for glam::Vec3 {
    fn from_ffi(value: glam::Vec3) -> Self {
        value
    }

    fn to_ffi(self) -> glam::Vec3 {
        self
    }
}

impl FfiVector for glam::Vec2 {
    fn from_ffi(value: glam::Vec3) -> Self {
        value.truncate()
    }

    fn to_ffi(self) -> glam::Vec3 {
        self.extend(0.0)
    }
}

/// Read a UTF-8 name argument.
///
/// # Safety
///
/// `name` must point to `len` readable bytes when `len > 0`.
pub(super) unsafe fn name_arg<'a>(name: *const u8, len: i32) -> Result<&'a str, StatusCode> {
    if len < 0 || (name.is_null() && len > 0) {
        return Err(null_pointer());
    }
    if len == 0 {
        return Ok("");
    }
    let bytes = unsafe { std::slice::from_raw_parts(name, len as usize) };
    std::str::from_utf8(bytes).map_err(|_| {
        set_last_error("parameter name is not valid UTF-8");
        StatusCode::InvalidArgument
    })
}
