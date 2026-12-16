use acacia_rhi::{DescriptorValidationError, RhiError, RhiResult, SharedSurfaceTarget};
use ash::vk;
use raw_window_handle::{HandleError, RawDisplayHandle, RawWindowHandle};

use super::{error::surface_error, instance::VulkanInstance};

pub(super) struct PlatformSurface {
    pub value: vk::SurfaceKHR,
    pub target: SharedSurfaceTarget,
}

impl VulkanInstance {
    pub(super) fn create_platform_surface(&self, target: SharedSurfaceTarget) -> RhiResult<PlatformSurface> {
        if !self.surface_extension_enabled() {
            return Err(RhiError::Unsupported {
                operation: "Vulkan surface creation without VK_KHR_surface",
            });
        }
        let display = target
            .get()
            .display_handle()
            .map_err(|error| invalid_handle("display", error))?
            .as_raw();
        let window = target
            .get()
            .window_handle()
            .map_err(|error| invalid_handle("window", error))?
            .as_raw();
        let value = match (display, window) {
            (RawDisplayHandle::Xlib(display), RawWindowHandle::Xlib(window)) => {
                if !self.xlib_surface_extension_enabled() {
                    return Err(missing_extension("Vulkan Xlib surface creation"));
                }
                let display = display.display.ok_or(RhiError::InvalidDescriptor {
                    object: "surface",
                    reason: DescriptorValidationError::NullNativeDisplayHandle { platform: "Xlib" },
                })?;
                let create_info = vk::XlibSurfaceCreateInfoKHR::default()
                    .dpy(display.as_ptr().cast())
                    .window(window.window);
                let loader = ash::khr::xlib_surface::Instance::new(self.entry(), self.raw());
                // SAFETY: both raw handles came from the retained target, the matching instance
                // extension is enabled, and the target outlives the returned surface.
                unsafe { loader.create_xlib_surface(&create_info, None) }
                    .map_err(|error| surface_error("failed to create an Xlib surface", error))?
            }
            (RawDisplayHandle::Xcb(display), RawWindowHandle::Xcb(window)) => {
                if !self.xcb_surface_extension_enabled() {
                    return Err(missing_extension("Vulkan XCB surface creation"));
                }
                let connection = display.connection.ok_or(RhiError::InvalidDescriptor {
                    object: "surface",
                    reason: DescriptorValidationError::NullNativeDisplayHandle { platform: "XCB" },
                })?;
                let create_info = vk::XcbSurfaceCreateInfoKHR::default()
                    .connection(connection.as_ptr().cast())
                    .window(window.window.get());
                let loader = ash::khr::xcb_surface::Instance::new(self.entry(), self.raw());
                // SAFETY: both raw handles came from the retained target, the matching instance
                // extension is enabled, and the target outlives the returned surface.
                unsafe { loader.create_xcb_surface(&create_info, None) }
                    .map_err(|error| surface_error("failed to create an XCB surface", error))?
            }
            (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) => {
                if !self.wayland_surface_extension_enabled() {
                    return Err(missing_extension("Vulkan Wayland surface creation"));
                }
                let create_info = vk::WaylandSurfaceCreateInfoKHR::default()
                    .display(display.display.as_ptr())
                    .surface(window.surface.as_ptr());
                let loader = ash::khr::wayland_surface::Instance::new(self.entry(), self.raw());
                // SAFETY: both raw handles came from the retained target, the matching instance
                // extension is enabled, and the target outlives the returned surface.
                unsafe { loader.create_wayland_surface(&create_info, None) }
                    .map_err(|error| surface_error("failed to create a Wayland surface", error))?
            }
            (RawDisplayHandle::Windows(_), RawWindowHandle::Win32(window)) => {
                if !self.win32_surface_extension_enabled() {
                    return Err(missing_extension("Vulkan Win32 surface creation"));
                }
                let create_info = vk::Win32SurfaceCreateInfoKHR::default()
                    .hinstance(window.hinstance.map_or(0, |handle| handle.get()))
                    .hwnd(window.hwnd.get());
                let loader = ash::khr::win32_surface::Instance::new(self.entry(), self.raw());
                // SAFETY: both raw handles came from the retained target, the matching instance
                // extension is enabled, and the target outlives the returned surface.
                unsafe { loader.create_win32_surface(&create_info, None) }
                    .map_err(|error| surface_error("failed to create a Win32 surface", error))?
            }
            (RawDisplayHandle::Android(_), RawWindowHandle::AndroidNdk(window)) => {
                if !self.android_surface_extension_enabled() {
                    return Err(missing_extension("Vulkan Android surface creation"));
                }
                let create_info =
                    vk::AndroidSurfaceCreateInfoKHR::default().window(window.a_native_window.as_ptr().cast());
                let loader = ash::khr::android_surface::Instance::new(self.entry(), self.raw());
                // SAFETY: the native window came from the retained target, the matching instance
                // extension is enabled, and the target outlives the returned surface.
                unsafe { loader.create_android_surface(&create_info, None) }
                    .map_err(|error| surface_error("failed to create an Android surface", error))?
            }
            _ => {
                return Err(RhiError::InvalidDescriptor {
                    object: "surface",
                    reason: DescriptorValidationError::UnsupportedWindowHandle { backend: "Vulkan" },
                });
            }
        };
        Ok(PlatformSurface { value, target })
    }
}

fn missing_extension(operation: &'static str) -> RhiError {
    RhiError::Unsupported { operation }
}

fn invalid_handle(kind: &'static str, error: HandleError) -> RhiError {
    let reason = match error {
        HandleError::NotSupported => DescriptorValidationError::RawWindowHandleNotSupported { kind },
        _ => DescriptorValidationError::RawWindowHandleUnavailable { kind },
    };
    RhiError::InvalidDescriptor {
        object: "surface",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/surface_platform/mod.rs"]
mod tests;
