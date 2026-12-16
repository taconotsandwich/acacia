use std::sync::Arc;

use acacia_rhi::{DescriptorValidationError, RhiError, SharedSurfaceTarget};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
    XlibDisplayHandle, XlibWindowHandle,
};

use crate::vulkan::live_device::live_instance;

struct NullXlibSurfaceTarget;

impl HasDisplayHandle for NullXlibSurfaceTarget {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: passing a null Xlib display handle triggers surface validation before any X11 call.
        Ok(unsafe { DisplayHandle::borrow_raw(RawDisplayHandle::Xlib(XlibDisplayHandle::new(None, 0))) })
    }
}

impl HasWindowHandle for NullXlibSurfaceTarget {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: window id 1 is never dereferenced because null display validation fails first.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Xlib(XlibWindowHandle::new(1))) })
    }
}

#[test]
fn xlib_surface_creation_with_enabled_extension_validates_null_display() {
    let Some(instance) = live_instance() else {
        return;
    };
    if !instance.surface_extension_enabled() || !instance.xlib_surface_extension_enabled() {
        return;
    }
    let error = match instance.create_platform_surface(SharedSurfaceTarget::new(Arc::new(NullXlibSurfaceTarget))) {
        Ok(_) => panic!("null Xlib display is rejected after checking extension enablement"),
        Err(error) => error,
    };
    assert!(
        matches!(
            error,
            RhiError::InvalidDescriptor {
                object: "surface",
                reason: DescriptorValidationError::NullNativeDisplayHandle { platform: "Xlib" },
            }
        ),
        "expected null Xlib display InvalidDescriptor, got {error:?}",
    );
}
