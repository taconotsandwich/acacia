use super::*;
/// Whether presentation calls can reach `canvas_entity` from this thread: it
/// is alive in the world entered here, or, on a thread that enters none, the
/// bound presentation proxy presents it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_presentation_canvas_alive(canvas_entity: FfiEntity) -> acacia_scripting_core::FfiBool {
    acacia_scripting_core::abi::guard(|| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        with_world(|world| world.is_alive(canvas))
            .or_else(|| acacia_ui_script::UiPresentationProxy::bound().map(|proxy| proxy.presents(canvas)))
            .map(acacia_scripting_core::FfiBool::from)
            .unwrap_or(acacia_scripting_core::FfiBool::FALSE)
    })
}
