use std::sync::{Arc, Weak};

use acacia_rhi::{ObjectKind, SharedSurfaceTarget, SurfaceFrameHandle, table::Table};
use wgpu::rwh::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    WebWindowHandle, WindowHandle,
};

use super::create_surface;

#[test]
fn surface_frame_token_is_move_only_at_the_table_boundary() {
    let mut frames = Table::new(ObjectKind::Surface, 12);
    let token: SurfaceFrameHandle = frames.insert(());
    frames.remove(token).expect("the acquired token is live");
    assert!(frames.remove(token).is_err());
}

/// A window target that is only an id, for a backend that never reads it.
struct IdOnlyWindow;

impl HasWindowHandle for IdOnlyWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::Web(WebWindowHandle::new(1));
        // SAFETY: a web window handle holds only an id and borrows nothing;
        // the noop backend below never reads it.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl HasDisplayHandle for IdOnlyWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::web())
    }
}

#[test]
fn the_surface_keeps_its_window_target_alive_until_it_drops() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::NOOP,
        backend_options: wgpu::BackendOptions {
            noop: wgpu::NoopBackendOptions {
                enable: true,
                ..Default::default()
            },
            ..Default::default()
        },
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let window = Arc::new(IdOnlyWindow);
    let target: Weak<IdOnlyWindow> = Arc::downgrade(&window);
    let surface = create_surface(&instance, SharedSurfaceTarget::new(window))
        .expect("the noop backend creates a surface for any handle");
    assert!(
        target.upgrade().is_some(),
        "the surface holds the last reference to its window target"
    );
    drop(surface);
    assert!(
        target.upgrade().is_none(),
        "dropping the surface frees its window target"
    );
}
