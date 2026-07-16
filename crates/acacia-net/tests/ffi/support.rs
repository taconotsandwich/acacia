use super::*;

#[cfg(feature = "quic")]
pub(super) unsafe extern "C" fn accept_bounded_join_ticket(
    _context: usize,
    ticket_ptr: *const u8,
    ticket_len: i32,
) -> u8 {
    u8::from(!ticket_ptr.is_null() && ticket_len > 0)
}

pub(super) fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Single-app helper: build an `App`, install `NetPlugin` with a
/// loopback transport, park `&mut World` on the thread-local pointer.
/// Returns the `App`; caller is responsible for `clear_world_ptr()` at
/// the end (Drop pattern is harder because we want repeated reborrow
/// windows during a test).
pub(super) fn boot_app(port: u16, fabric: &LoopbackFabric) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    app.add_plugin(plugin);
    app.run_once();
    app
}

pub(super) fn read_error() -> String {
    let mut buf = vec![0u8; 512];
    let len = unsafe { acacia_get_last_error(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 1 {
        return String::new();
    }
    std::str::from_utf8(&buf[..len as usize - 1])
        .unwrap()
        .to_owned()
    // safe: the buffer is sized > 1 only if a real error was set.
}

pub(super) fn event_detail(event: &FfiNetEvent) -> &str {
    std::str::from_utf8(&event.detail[..event.detail_len as usize])
        .expect("FFI event detail must be valid UTF-8")
}
