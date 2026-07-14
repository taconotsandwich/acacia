use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard, OnceLock};

use acacia_ecs::world::World;

thread_local! {
    static WORLD_CONTEXT: RefCell<ScriptWorldContext> =
        const { RefCell::new(ScriptWorldContext::empty()) };
}

static WORLD_BORROWS: OnceLock<Mutex<HashMap<usize, BorrowState>>> = OnceLock::new();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BorrowState {
    Unborrowed,
    Shared(usize),
    Exclusive,
}

struct ScriptWorldContext {
    world: *mut World,
    borrow: BorrowState,
}

impl ScriptWorldContext {
    const fn empty() -> Self {
        Self {
            world: std::ptr::null_mut(),
            borrow: BorrowState::Unborrowed,
        }
    }

    fn can_clear(&self) -> bool {
        matches!(self.borrow, BorrowState::Unborrowed)
    }

    fn can_set(&self, world: *mut World) -> bool {
        if world.is_null() {
            return self.can_clear();
        }

        self.can_clear() && self.world.is_null()
    }
}

#[derive(Clone, Copy)]
enum BorrowKind {
    Shared,
    Exclusive,
}

struct WorldBorrowGuard {
    kind: BorrowKind,
    ptr: *mut World,
    _not_send: PhantomData<*mut ()>,
}

impl Drop for WorldBorrowGuard {
    fn drop(&mut self) {
        WORLD_CONTEXT.with(|ctx| {
            let mut ctx = ctx.borrow_mut();
            match (self.kind, ctx.borrow) {
                (BorrowKind::Shared, BorrowState::Shared(1)) => {
                    ctx.borrow = BorrowState::Unborrowed;
                }
                (BorrowKind::Shared, BorrowState::Shared(count)) if count > 1 => {
                    ctx.borrow = BorrowState::Shared(count - 1);
                }
                (BorrowKind::Exclusive, BorrowState::Exclusive) => {
                    ctx.borrow = BorrowState::Unborrowed;
                }
                _ => {
                    let expected = match self.kind {
                        BorrowKind::Shared => BorrowState::Shared(1),
                        BorrowKind::Exclusive => BorrowState::Exclusive,
                    };
                    debug_assert_eq!(
                        ctx.borrow, expected,
                        "script world borrow state changed outside its guard"
                    );
                    ctx.borrow = BorrowState::Unborrowed;
                }
            }
        });
        release_world_borrow(self.ptr, self.kind);
    }
}

/// RAII guard for a scripting dispatch window.
///
/// Dropping this guard clears the thread-local World pointer, including during
/// unwinding. Use this for callback dispatch paths instead of manually pairing
/// `set_world_ptr` and `clear_world_ptr`.
pub struct ScriptWorldContextGuard {
    ptr: *mut World,
    active: bool,
    _not_send: PhantomData<*mut ()>,
}

impl Drop for ScriptWorldContextGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }

        WORLD_CONTEXT.with(|ctx| {
            let mut ctx = ctx.borrow_mut();
            debug_assert_eq!(
                ctx.world, self.ptr,
                "script world context guard cleared a different world"
            );
            debug_assert!(
                ctx.can_clear(),
                "script world context dropped while a borrow is active"
            );
            if ctx.world == self.ptr && ctx.can_clear() {
                ctx.world = std::ptr::null_mut();
            }
        });
        self.active = false;
    }
}

/// Set the thread-local World pointer. Call before dispatching into FFI code
/// that needs World access.
///
/// Returns `false` if another World pointer is already active or if a borrow is
/// currently in progress. Existing callers may ignore the return value; failed
/// sets leave the current context unchanged.
pub fn set_world_ptr(world: *mut World) -> bool {
    WORLD_CONTEXT.with(|ctx| {
        let mut ctx = ctx.borrow_mut();
        if !ctx.can_set(world) {
            return false;
        }
        ctx.world = world;
        true
    })
}

/// Clear the thread-local World pointer. Call after the dispatch window ends.
///
/// Returns `false` if a borrow is currently active. Existing callers may ignore
/// the return value; failed clears leave the current context unchanged.
pub fn clear_world_ptr() -> bool {
    WORLD_CONTEXT.with(|ctx| {
        let mut ctx = ctx.borrow_mut();
        if !ctx.can_clear() {
            return false;
        }
        ctx.world = std::ptr::null_mut();
        true
    })
}

pub fn current_world_address() -> Option<usize> {
    WORLD_CONTEXT.with(|context| {
        let world = context.borrow().world;
        (!world.is_null()).then_some(world as usize)
    })
}

/// Enter a dispatch window and clear the thread-local World pointer when the
/// returned guard is dropped.
pub fn enter_world_ptr(world: *mut World) -> Option<ScriptWorldContextGuard> {
    if world.is_null() {
        return None;
    }

    WORLD_CONTEXT.with(|ctx| {
        let mut ctx = ctx.borrow_mut();
        if !ctx.can_set(world) || !ctx.world.is_null() {
            return None;
        }
        ctx.world = world;
        Some(ScriptWorldContextGuard {
            ptr: world,
            active: true,
            _not_send: PhantomData,
        })
    })
}

pub fn is_active_world_ptr(world: *const World) -> bool {
    if world.is_null() {
        return false;
    }
    WORLD_CONTEXT.with(|context| std::ptr::eq(context.borrow().world, world.cast_mut()))
}

pub fn has_active_world_ptr() -> bool {
    WORLD_CONTEXT.with(|context| !context.borrow().world.is_null())
}

fn world_borrows() -> MutexGuard<'static, HashMap<usize, BorrowState>> {
    WORLD_BORROWS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn world_key(world: *mut World) -> usize {
    world.cast::<()>() as usize
}

fn acquire_world_borrow(world: *mut World, kind: BorrowKind) -> bool {
    let key = world_key(world);
    let mut borrows = world_borrows();

    match (kind, borrows.get(&key).copied()) {
        (BorrowKind::Shared, None) => {
            borrows.insert(key, BorrowState::Shared(1));
            true
        }
        (BorrowKind::Shared, Some(BorrowState::Shared(count))) => {
            borrows.insert(key, BorrowState::Shared(count + 1));
            true
        }
        (BorrowKind::Shared, Some(BorrowState::Exclusive)) => false,
        (BorrowKind::Shared, Some(BorrowState::Unborrowed)) => {
            borrows.insert(key, BorrowState::Shared(1));
            true
        }
        (BorrowKind::Exclusive, None | Some(BorrowState::Unborrowed)) => {
            borrows.insert(key, BorrowState::Exclusive);
            true
        }
        (BorrowKind::Exclusive, Some(BorrowState::Shared(_) | BorrowState::Exclusive)) => false,
    }
}

fn release_world_borrow(world: *mut World, kind: BorrowKind) {
    let key = world_key(world);
    let mut borrows = world_borrows();

    match (kind, borrows.get(&key).copied()) {
        (BorrowKind::Shared, Some(BorrowState::Shared(1))) => {
            borrows.remove(&key);
        }
        (BorrowKind::Shared, Some(BorrowState::Shared(count))) if count > 1 => {
            borrows.insert(key, BorrowState::Shared(count - 1));
        }
        (BorrowKind::Exclusive, Some(BorrowState::Exclusive)) => {
            borrows.remove(&key);
        }
        _ => {
            debug_assert!(
                matches!(
                    (kind, borrows.get(&key).copied()),
                    (BorrowKind::Shared, Some(BorrowState::Shared(_)))
                        | (BorrowKind::Exclusive, Some(BorrowState::Exclusive))
                ),
                "script world global borrow state changed outside its guard"
            );
            borrows.remove(&key);
        }
    }
}

fn borrow_world() -> Option<WorldBorrowGuard> {
    WORLD_CONTEXT.with(|ctx| {
        let mut ctx = ctx.borrow_mut();
        if ctx.world.is_null() {
            return None;
        }

        let next_local_borrow = match ctx.borrow {
            BorrowState::Unborrowed => BorrowState::Shared(1),
            BorrowState::Shared(count) => BorrowState::Shared(count + 1),
            BorrowState::Exclusive => return None,
        };

        if !acquire_world_borrow(ctx.world, BorrowKind::Shared) {
            return None;
        }

        ctx.borrow = next_local_borrow;

        Some(WorldBorrowGuard {
            kind: BorrowKind::Shared,
            ptr: ctx.world,
            _not_send: PhantomData,
        })
    })
}

fn borrow_world_mut() -> Option<WorldBorrowGuard> {
    WORLD_CONTEXT.with(|ctx| {
        let mut ctx = ctx.borrow_mut();
        if ctx.world.is_null() || !matches!(ctx.borrow, BorrowState::Unborrowed) {
            return None;
        }

        if !acquire_world_borrow(ctx.world, BorrowKind::Exclusive) {
            return None;
        }

        ctx.borrow = BorrowState::Exclusive;
        Some(WorldBorrowGuard {
            kind: BorrowKind::Exclusive,
            ptr: ctx.world,
            _not_send: PhantomData,
        })
    })
}

/// Execute a closure with shared access to the World.
/// Returns None if no World pointer is currently set or a mutable borrow is
/// active.
pub fn with_world<R>(f: impl FnOnce(&World) -> R) -> Option<R> {
    let guard = borrow_world()?;
    Some(f(unsafe { &*guard.ptr }))
}

/// Execute a closure with exclusive access to the World.
/// Returns None if no World pointer is currently set or any borrow is active.
pub fn with_world_mut<R>(f: impl FnOnce(&mut World) -> R) -> Option<R> {
    let guard = borrow_world_mut()?;
    Some(f(unsafe { &mut *guard.ptr }))
}

/// Execute a closure while temporarily denying all script FFI world access on
/// this thread.
///
/// Use this around managed callbacks that receive raw ECS storage pointers. If
/// such callbacks reenter FFI and mutate the world, archetype moves can
/// invalidate those raw pointers. When no script world context is active this
/// simply runs the closure.
pub fn with_world_access_blocked<R>(f: impl FnOnce() -> R) -> Option<R> {
    let context_active = WORLD_CONTEXT.with(|ctx| !ctx.borrow().world.is_null());
    if !context_active {
        return Some(f());
    }

    let guard = borrow_world_mut()?;
    let result = f();
    drop(guard);
    Some(result)
}

#[cfg(test)]
#[path = "world_ptr/tests.rs"]
mod tests;
