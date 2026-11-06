#[cfg(test)]
use alloc::string::String;
#[cfg(test)]
use alloc::vec::Vec;

#[cfg(not(test))]
unsafe extern "C" {
    fn acacia_host_on_panic(msg_ptr: *const u8, msg_len: usize);
    fn acacia_host_log(level: u8, msg_ptr: *const u8, msg_len: usize);
}

#[cfg(not(test))]
pub(super) fn on_panic(message: &[u8]) {
    // SAFETY: firmware keeps the panic hook callable and the slice lives through the call.
    unsafe { acacia_host_on_panic(message.as_ptr(), message.len()) };
}

#[cfg(not(test))]
pub(super) fn log(level: u8, message: &[u8]) {
    // SAFETY: firmware keeps the log hook callable and the slice lives through the call.
    unsafe { acacia_host_log(level, message.as_ptr(), message.len()) };
}

#[cfg(test)]
static PANIC_MESSAGES: spin::Mutex<Vec<String>> = spin::Mutex::new(Vec::new());
#[cfg(test)]
static LOG_MESSAGES: spin::Mutex<Vec<String>> = spin::Mutex::new(Vec::new());

#[cfg(test)]
fn message(msg_ptr: *const u8, msg_len: usize) -> String {
    // SAFETY: test callers provide a readable byte range for the duration of the call.
    let bytes = unsafe { core::slice::from_raw_parts(msg_ptr, msg_len) };
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_host_on_panic(msg_ptr: *const u8, msg_len: usize) {
    PANIC_MESSAGES.lock().push(message(msg_ptr, msg_len));
}

#[cfg(test)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_host_log(_level: u8, msg_ptr: *const u8, msg_len: usize) {
    LOG_MESSAGES.lock().push(message(msg_ptr, msg_len));
}

#[cfg(test)]
pub(super) fn on_panic(message: &[u8]) {
    acacia_host_on_panic(message.as_ptr(), message.len());
}

#[cfg(test)]
pub(super) fn log(level: u8, message: &[u8]) {
    acacia_host_log(level, message.as_ptr(), message.len());
}

#[cfg(test)]
pub(super) fn __reset_for_tests() {
    PANIC_MESSAGES.lock().clear();
    LOG_MESSAGES.lock().clear();
}

#[cfg(test)]
pub(super) fn __panic_messages_for_tests() -> Vec<String> {
    PANIC_MESSAGES.lock().clone()
}
