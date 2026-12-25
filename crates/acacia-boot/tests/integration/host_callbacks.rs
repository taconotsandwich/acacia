use std::sync::Mutex;

static LOG_MESSAGES: Mutex<Vec<(u8, Vec<u8>)>> = Mutex::new(Vec::new());

#[unsafe(no_mangle)]
unsafe extern "C" fn acacia_host_log(level: u8, message: *const u8, length: usize) {
    // SAFETY: the host callback contract keeps these bytes readable for the call.
    let bytes = unsafe { std::slice::from_raw_parts(message, length) };
    LOG_MESSAGES.lock().unwrap().push((level, bytes.to_vec()));
}

#[unsafe(no_mangle)]
extern "C" fn acacia_host_on_panic(_message: *const u8, _length: usize) {
    // This fixture never requests a panic; do not continue after an unexpected one.
    std::process::abort();
}

#[test]
fn invalid_bare_host_content_reaches_the_hosts_log_callback() {
    let content = b"not an acacia content image";
    // SAFETY: content stays readable and the null seed requests the default seed.
    let status =
        unsafe { acacia_boot::shell_bare::acacia_host_init(content.as_ptr(), content.len(), std::ptr::null()) };
    assert_eq!(status, acacia_boot::shell_bare::ACACIA_HOST_ERR_BOOT);
    let messages = LOG_MESSAGES.lock().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].0, 3);
    assert!(!messages[0].1.is_empty());
    assert_eq!(
        acacia_boot::shell_bare::acacia_host_exit_code(),
        acacia_boot::shell_bare::ACACIA_HOST_ERR_NOT_INIT
    );
}
