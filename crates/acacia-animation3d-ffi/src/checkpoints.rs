use super::{FfiEntity, StatusCode, with_world};
use acacia_animation_ffi::checkpoints::issue_domain;
use acacia_animation3d::engine::checkpoints::CHECKPOINT_DOMAIN_3D;
use acacia_ffi_abi::{Out, guard};

/// Request capture at the completed animation update boundary. The owned handle
/// must be released, including after a failed capture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_capture_checkpoint(entity: FfiEntity, mut out: Out<'_, u64>) -> StatusCode {
    guard(|| {
        if out.is_null() {
            return StatusCode::InvalidArgument;
        }
        out.reborrow().write(0);
        with_animator!(entity, |_animator| {
            match with_world(|world| issue_domain(world, entity.into(), CHECKPOINT_DOMAIN_3D))
                .unwrap_or(Err(StatusCode::NotReady))
            {
                Ok(id) => {
                    out.write(id);
                    StatusCode::Ok
                }
                Err(status) => status,
            }
        })
    })
}

#[cfg(test)]
#[path = "tests/checkpoints.rs"]
mod tests;
