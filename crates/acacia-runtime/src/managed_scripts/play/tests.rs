use std::cell::Cell;

mod cleanup;
mod detach;
mod reload;

thread_local! {
    static EXIT_CALLS: Cell<usize> = const { Cell::new(0) };
}

unsafe extern "C" fn fake_enter(
    _buf_ptr: *const u8,
    _buf_len: i32,
    _out_buf_ptr: *mut *mut u8,
    _out_buf_len: *mut i32,
) -> i32 {
    0
}

unsafe extern "C" fn fake_exit() {
    EXIT_CALLS.with(|calls| calls.set(calls.get() + 1));
}

unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

fn reset_exit_calls() {
    EXIT_CALLS.with(|calls| calls.set(0));
}

fn exit_calls() -> usize {
    EXIT_CALLS.with(Cell::get)
}

fn install_exit_dispatcher(world: &mut acacia_ecs::World) {
    world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        exit: Some(fake_exit),
        free: fake_free,
        apply_project_renderer: None,
    });
}

fn entity_bits(entity: acacia_core::Entity) -> u64 {
    (entity.generation() as u64) << 32 | u64::from(entity.index())
}
