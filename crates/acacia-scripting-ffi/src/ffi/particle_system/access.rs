use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

/// The `dimension` code of a `ParticleSystem2D`.
pub(super) const DIMENSION_2D: u8 = 1;
/// The `dimension` code of a `ParticleSystem3D`.
pub(super) const DIMENSION_3D: u8 = 2;

/// Run `$body` against the particle system `$dimension` names on
/// `$entity`, through `$access` (`read_component_or_report` or
/// `write_component_or_report`), and return its status. The body is
/// expanded once per dimension, so it may call any method both components
/// share; vectors convert through [`FfiVector`].
macro_rules! with_particle_system {
    ($access:ident, $entity:expr, $dimension:expr, |$system:ident| $body:expr) => {{
        let entity = acacia_core::Entity::from($entity);
        let dimension: u8 = $dimension;
        match dimension {
            #[cfg(feature = "acacia-particles3d")]
            $crate::ffi::particle_system::access::DIMENSION_3D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::ParticleSystem3D, _>(
                    entity,
                    "entity has no ParticleSystem3D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            #[cfg(feature = "acacia-particles2d")]
            $crate::ffi::particle_system::access::DIMENSION_2D => {
                acacia_scripting_core::ffi::access::$access::<acacia_vfx::ParticleSystem2D, _>(
                    entity,
                    "entity has no ParticleSystem2D",
                    |$system| $body,
                )
                .unwrap_or_else(|status| status)
            }
            other => $crate::ffi::particle_system::access::unsupported_dimension(other),
        }
    }};
}
pub(super) use with_particle_system;

/// The status of a call naming a dimension this build has no particle
/// system for.
pub(crate) fn unsupported_dimension(dimension: u8) -> StatusCode {
    match dimension {
        DIMENSION_2D => {
            set_last_error("this build has no 2D particles");
            StatusCode::ComponentNotFound
        }
        DIMENSION_3D => {
            set_last_error("this build has no 3D particles");
            StatusCode::ComponentNotFound
        }
        _ => {
            set_last_error("dimension must be 1 (2D) or 2 (3D)");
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
