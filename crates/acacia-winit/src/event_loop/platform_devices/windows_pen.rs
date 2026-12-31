//! Windows stylus/pen bridge over `WM_POINTER*` and `GetPointerPenInfo`.

use acacia_input_core::provider::PEN_DEVICE_ID;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Input::Pointer::{GetPointerPenInfo, GetPointerType, POINTER_PEN_INFO};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PT_PEN, WM_NCDESTROY, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERENTER, WM_POINTERLEAVE, WM_POINTERUP,
    WM_POINTERUPDATE,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::super::input::SharedInputQueue;
use super::super::pen_and_sensors::pen::{pen_device_description, pen_sample_from_windows_pen};

const SUBCLASS_ID: usize = 0xAC4C_1A01;

struct SubclassContext {
    input_queue: SharedInputQueue,
}

/// Active `SetWindowSubclass` guard for a Windows HWND. Removes the subclass
/// and frees its context cleanly on drop or `WM_NCDESTROY`.
pub(in super::super) struct WindowsPenHook {
    hwnd: HWND,
    context_ptr: *mut SubclassContext,
}

impl WindowsPenHook {
    pub(in super::super) fn install(window: &Window, input_queue: SharedInputQueue) -> Option<Self> {
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return None;
        };
        let hwnd = win32.hwnd.get() as HWND;
        let context_ptr = Box::into_raw(Box::new(SubclassContext { input_queue }));
        // SAFETY: `hwnd` is a valid top-level window handle on the UI thread,
        // `pen_subclass_proc` has `extern "system"` ABI, and `context_ptr` is
        // freed exactly once by whichever of `Drop` or `WM_NCDESTROY` observes
        // `RemoveWindowSubclass` returning non-zero.
        let installed = unsafe { SetWindowSubclass(hwnd, Some(pen_subclass_proc), SUBCLASS_ID, context_ptr as usize) };
        if installed == 0 {
            // SAFETY: subclass was not installed, so we still own `context_ptr`.
            unsafe { drop(Box::from_raw(context_ptr)) };
            return None;
        }
        Some(Self { hwnd, context_ptr })
    }
}

impl Drop for WindowsPenHook {
    fn drop(&mut self) {
        // SAFETY: `RemoveWindowSubclass` returns non-zero only if the subclass
        // is still attached (i.e. `WM_NCDESTROY` has not already detached and
        // reclaimed `context_ptr`).
        let removed = unsafe { RemoveWindowSubclass(self.hwnd, Some(pen_subclass_proc), SUBCLASS_ID) };
        if removed != 0 {
            // SAFETY: subclass removal succeeded here, so we exclusively own `context_ptr`.
            unsafe { drop(Box::from_raw(self.context_ptr)) };
        }
    }
}

unsafe extern "system" fn pen_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _subclass_id: usize,
    ref_data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: removing our own subclass on window destruction; only the
        // caller that sees non-zero frees `ref_data`.
        let removed = unsafe { RemoveWindowSubclass(hwnd, Some(pen_subclass_proc), SUBCLASS_ID) };
        if removed != 0 && ref_data != 0 {
            // SAFETY: `ref_data` came from `Box::into_raw` in `WindowsPenHook::install`.
            unsafe { drop(Box::from_raw(ref_data as *mut SubclassContext)) };
        }
        // SAFETY: forwarding the message along the Win32 subclass chain.
        return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    }

    if matches!(
        msg,
        WM_POINTERENTER | WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERLEAVE | WM_POINTERCAPTURECHANGED
    ) && ref_data != 0
    {
        let pointer_id = (wparam & 0xFFFF) as u32;
        let mut pointer_type = 0i32;
        // SAFETY: `pointer_type` is a valid out-pointer for `GetPointerType`.
        let got_type = unsafe { GetPointerType(pointer_id, &raw mut pointer_type) };
        if got_type != 0 && pointer_type == PT_PEN {
            // SAFETY: `POINTER_PEN_INFO` is a plain Win32 C struct.
            let mut info: POINTER_PEN_INFO = unsafe { core::mem::zeroed() };
            // SAFETY: `info` is a valid writable `POINTER_PEN_INFO`.
            if unsafe { GetPointerPenInfo(pointer_id, &raw mut info) } != 0 {
                let mut pt: POINT = info.pointerInfo.ptPixelLocation;
                // SAFETY: `hwnd` is the current window and `pt` is a valid `POINT`.
                unsafe {
                    let _ = ScreenToClient(hwnd, &raw mut pt);
                }
                let leaving = matches!(msg, WM_POINTERLEAVE | WM_POINTERCAPTURECHANGED);
                let sample = pen_sample_from_windows_pen(
                    [pt.x as f32, pt.y as f32],
                    info.pressure,
                    info.tiltX,
                    info.tiltY,
                    info.rotation,
                    info.penFlags,
                    info.pointerInfo.pointerFlags,
                    leaving,
                );
                // SAFETY: `ref_data` stays live while this subclass is installed.
                let context = unsafe { &*(ref_data as *const SubclassContext) };
                if let Ok(mut queue) = context.input_queue.lock() {
                    queue.ensure_device(PEN_DEVICE_ID, pen_device_description);
                    queue.push_pen_sample(sample);
                }
            }
        }
    }

    // SAFETY: forwarding the message along the Win32 subclass chain.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
