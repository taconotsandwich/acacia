//! Cross-crate engine plumbing for windowing that sits outside the game script API.

use acacia_app::App;

use crate::WindowDescriptor;
pub use crate::clipboard::task::{
    CheckedClipboardWindow, apply_read_clipboard_text, apply_write_clipboard_text, check_clipboard_window,
    read_window_clipboard_text, write_window_clipboard_text,
};
use crate::cursor::{PointerCapabilities, UnsupportedPointerOperation};
pub use crate::file_dialog::{
    CheckedFileDialogRequest, apply_open_file_dialog, apply_save_file_dialog, check_file_dialog_options,
    check_file_dialog_request, open_window_file_dialog, save_window_file_dialog,
};
pub use crate::icon::{
    CheckedWindowIcon, apply_set_window_icon, check_set_window_icon, check_set_window_icon_values, set_window_icon,
};
pub use crate::input::advance_window_input_frames;
pub use crate::logical_sizes::{LogicalSizes, keep_logical_sizes, physical_size, track_logical_sizes};
pub use crate::monitors::report_monitors;
pub use crate::open_files::PendingOpenFiles;
pub use crate::orientation::{orientation_of_size, orientations_of};
pub use crate::player::{apply_player_settings, player_window_descriptor, record_primary_pointer, reset_player_cursor};
pub use crate::writes::{
    CheckedWindowCommand, CheckedWindowDescriptor, apply_create_window_queue, apply_create_window_state,
    apply_window_command_queue, apply_window_command_state, check_create_window, check_window_command,
    check_window_command_values, check_window_descriptor_values, create_window, read_dropped_files, read_window_state,
    window_error_code, window_ids, write_window,
};

/// Validate pointer-related window descriptor flags against platform capabilities.
pub fn validate_window_descriptor_pointer(
    descriptor: &WindowDescriptor,
    capabilities: PointerCapabilities,
) -> Result<(), UnsupportedPointerOperation> {
    descriptor.validate_pointer(capabilities)
}

/// Install the desktop native file dialog host on `app` when `native-dialogs`
/// is enabled on a desktop client build; no-op on server, web and mobile.
pub fn install_native_file_dialogs(app: &mut App) {
    #[cfg(all(
        feature = "native-dialogs",
        not(feature = "server"),
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ))]
    crate::native_dialogs::serve_file_dialogs(app);
    #[cfg(not(all(
        feature = "native-dialogs",
        not(feature = "server"),
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    )))]
    let _ = app;
}
