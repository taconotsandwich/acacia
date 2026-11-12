//! The script world context: the thread-local slot through which managed
//! callbacks reach the world that native code is running them for.
//!
//! The slot is a stack of frames. Every frame pointer derives from a live
//! exclusive borrow that its owner hands over for the frame's whole lifetime
//! and does not touch again until the frame pops. A frame lends its world to
//! one party at a time: host code ([`WorldScope::with_mut`],
//! [`with_active_world`]) or managed callbacks ([`with_world`],
//! [`with_world_mut`]). When host code that holds the world crosses into
//! managed code, [`cross_world`] pushes a nested frame derived from the
//! host's own borrow, so a callback that re-enters always reaches the world
//! through the borrow that is live at that moment.

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::ptr::NonNull;

use acacia_ecs::world::World;

thread_local! {
    static FRAMES: RefCell<Vec<WorldFrame>> = const { RefCell::new(Vec::new()) };
    static NEXT_SERIAL: Cell<u64> = const { Cell::new(0) };
    static OWNED_WORLD: RefCell<Option<InstalledWorld<World>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BorrowState {
    /// Nobody holds the world; managed callbacks may borrow it.
    Unborrowed,
    /// Host code holds the world; only a crossing it makes may re-enter.
    Host,
    Shared(usize),
    Exclusive,
    /// Managed code holds raw storage pointers; nothing may borrow the world.
    Blocked,
}

#[derive(Clone, Copy)]
struct WorldFrame {
    world: NonNull<World>,
    serial: u64,
    /// Whether managed callbacks may borrow this frame's world.
    managed: bool,
    borrow: BorrowState,
}

fn frames_empty() -> bool {
    FRAMES.with(|frames| frames.borrow().is_empty())
}

fn push_frame(world: NonNull<World>, managed: bool) -> (usize, u64) {
    let serial = NEXT_SERIAL.with(|next| {
        let serial = next.get();
        next.set(serial + 1);
        serial
    });
    FRAMES.with(|frames| {
        let mut frames = frames.borrow_mut();
        frames.push(WorldFrame {
            world,
            serial,
            managed,
            borrow: BorrowState::Unborrowed,
        });
        (frames.len() - 1, serial)
    })
}

/// Pops the frame it pushed, also while unwinding.
struct FrameGuard {
    depth: usize,
    serial: u64,
}

impl FrameGuard {
    fn push(world: NonNull<World>, managed: bool) -> Self {
        let (depth, serial) = push_frame(world, managed);
        Self { depth, serial }
    }
}

impl Drop for FrameGuard {
    fn drop(&mut self) {
        let _ = FRAMES.try_with(|frames| {
            let mut frames = frames.borrow_mut();
            debug_assert!(
                frames.len() == self.depth + 1 && frames[self.depth].serial == self.serial,
                "script world frame popped out of order"
            );
            frames.truncate(self.depth);
        });
    }
}

/// One lend of the top frame's world; restores the frame when it ends, also
/// while unwinding.
struct Lend {
    depth: usize,
    serial: u64,
    world: NonNull<World>,
}

impl Lend {
    fn top(admit: impl FnOnce(&WorldFrame) -> Option<BorrowState>) -> Option<Self> {
        FRAMES.with(|frames| {
            let mut frames = frames.borrow_mut();
            let depth = frames.len().checked_sub(1)?;
            let frame = &mut frames[depth];
            frame.borrow = admit(frame)?;
            Some(Self {
                depth,
                serial: frame.serial,
                world: frame.world,
            })
        })
    }
}

impl Drop for Lend {
    fn drop(&mut self) {
        let _ = FRAMES.try_with(|frames| {
            let mut frames = frames.borrow_mut();
            let frame = frames
                .get_mut(self.depth)
                .filter(|frame| frame.serial == self.serial);
            debug_assert!(frame.is_some(), "script world lend outlived its frame");
            if let Some(frame) = frame {
                frame.borrow = match frame.borrow {
                    BorrowState::Shared(count) if count > 1 => BorrowState::Shared(count - 1),
                    _ => BorrowState::Unborrowed,
                };
            }
        });
    }
}

/// Host access to a world bound by [`enter_world`].
///
/// A scope exists only as the `&mut` its closure receives, so it can neither
/// outlive its frame nor leave this thread.
pub struct WorldScope {
    depth: usize,
    serial: u64,
    _not_send: PhantomData<*mut ()>,
}

impl WorldScope {
    /// Lend the bound world to host code. Managed callbacks cannot borrow it
    /// meanwhile, except through a crossing `f` makes with [`cross_world`].
    pub fn with_mut<R>(&mut self, f: impl FnOnce(&mut World) -> R) -> R {
        let (depth, serial) = (self.depth, self.serial);
        let lend = Lend::top(|frame| {
            assert!(
                frame.serial == serial && frame.borrow == BorrowState::Unborrowed,
                "world scope at depth {depth} is not the unborrowed top frame"
            );
            Some(BorrowState::Host)
        })
        .expect("world scope outlived its frame");
        // SAFETY: the frame pointer derives from the exclusive borrow
        // `enter_world` took for the frame's lifetime, and the frame is lent to
        // this call alone until `lend` drops: no managed borrow is live, and a
        // crossing made inside `f` derives its own frame from this reference.
        f(unsafe { &mut *lend.world.as_ptr() })
    }
}

/// Bind `world` as this thread's script world while `f` runs.
///
/// Returns `None` without running `f` when a world is already bound on this
/// thread.
pub fn enter_world<R>(world: &mut World, f: impl FnOnce(&mut WorldScope) -> R) -> Option<R> {
    if !frames_empty() {
        return None;
    }
    let frame = FrameGuard::push(NonNull::from(world), true);
    let mut scope = WorldScope {
        depth: frame.depth,
        serial: frame.serial,
        _not_send: PhantomData,
    };
    Some(f(&mut scope))
}

/// Run a managed crossing that host code makes while it holds `world`.
///
/// When `world` is the world the top frame lent to host code, the crossing
/// gets a nested frame derived from `world` itself, so managed callbacks reach
/// the world through the borrow that is live. A world held by a managed
/// borrow gets a nested frame that refuses managed access, as the borrow it
/// stands for does. Otherwise the frames stay as they are.
pub fn cross_world<R>(world: &mut World, cross: impl FnOnce() -> R) -> R {
    let world = NonNull::from(world);
    let managed = FRAMES.with(|frames| {
        frames
            .borrow()
            .last()
            .filter(|top| top.world == world)
            .map(|top| {
                debug_assert_ne!(
                    top.borrow,
                    BorrowState::Unborrowed,
                    "host code holds a world its frame did not lend"
                );
                top.managed && top.borrow == BorrowState::Host
            })
    });
    let Some(managed) = managed else {
        return cross();
    };
    let _frame = FrameGuard::push(world, managed);
    cross()
}

pub fn current_world_address() -> Option<usize> {
    FRAMES.with(|frames| {
        frames
            .borrow()
            .last()
            .map(|frame| frame.world.as_ptr() as usize)
    })
}

/// Execute a closure with shared access to the World.
/// Returns None if no World is bound or it is not available to managed
/// callbacks.
pub fn with_world<R>(f: impl FnOnce(&World) -> R) -> Option<R> {
    let lend = Lend::top(|frame| match frame.borrow {
        _ if !frame.managed => None,
        BorrowState::Unborrowed => Some(BorrowState::Shared(1)),
        BorrowState::Shared(count) => Some(BorrowState::Shared(count + 1)),
        _ => None,
    })?;
    // SAFETY: the frame pointer derives from an exclusive borrow lent for the
    // frame's lifetime, and the frame admits shared lends only while no host
    // or exclusive lend is live.
    Some(f(unsafe { lend.world.as_ref() }))
}

/// Execute a closure with exclusive access to the World.
/// Returns None if no World is bound, it is not available to managed
/// callbacks, or any borrow of it is active.
pub fn with_world_mut<R>(f: impl FnOnce(&mut World) -> R) -> Option<R> {
    let lend = Lend::top(|frame| {
        (frame.managed && frame.borrow == BorrowState::Unborrowed).then_some(BorrowState::Exclusive)
    })?;
    // SAFETY: the frame pointer derives from an exclusive borrow lent for the
    // frame's lifetime, and the frame admits no other lend until `lend` drops.
    Some(f(unsafe { &mut *lend.world.as_ptr() }))
}

/// Lend the bound world to native code that a managed callback invoked and
/// that may itself cross back into managed code. Unlike [`with_world_mut`],
/// crossings inside `f` may re-enter the world.
pub fn with_active_world<R>(f: impl FnOnce(&mut World) -> R) -> Option<R> {
    let lend = Lend::top(|frame| {
        (frame.managed && frame.borrow == BorrowState::Unborrowed).then_some(BorrowState::Host)
    })?;
    // SAFETY: as in `with_world_mut`; the host lend admits managed access only
    // through nested frames that `cross_world` derives from this reference.
    Some(f(unsafe { &mut *lend.world.as_ptr() }))
}

/// Execute a closure while temporarily denying all script FFI world access on
/// this thread.
///
/// Use this around managed callbacks that receive raw ECS storage pointers. If
/// such callbacks reenter FFI and mutate the world, archetype moves can
/// invalidate those raw pointers. When no world is bound, or host code holds
/// it, managed access is already refused and this simply runs the closure.
pub fn with_world_access_blocked<R>(f: impl FnOnce() -> R) -> Option<R> {
    let top = FRAMES.with(|frames| frames.borrow().last().map(|frame| frame.borrow));
    match top {
        None | Some(BorrowState::Host) => Some(f()),
        Some(BorrowState::Unborrowed) => {
            let _lend = Lend::top(|frame| {
                (frame.borrow == BorrowState::Unborrowed).then_some(BorrowState::Blocked)
            })?;
            Some(f())
        }
        Some(_) => None,
    }
}

/// A boxed owner whose world stays bound as this thread's script world
/// between host calls, for a session that managed code drives through the
/// FFI.
pub struct InstalledWorld<T> {
    owner: NonNull<T>,
    world: fn(&mut T) -> &mut World,
    serial: Option<u64>,
    _owns: PhantomData<Box<T>>,
    _not_send: PhantomData<*mut ()>,
}

impl<T> InstalledWorld<T> {
    /// Bind the world that `world` projects out of `owner`. Gives the owner
    /// back when a world is already bound on this thread.
    pub fn install(owner: Box<T>, world: fn(&mut T) -> &mut World) -> Result<Self, Box<T>> {
        if !frames_empty() {
            return Err(owner);
        }
        let mut installed = Self {
            owner: NonNull::from(Box::leak(owner)),
            world,
            serial: None,
            _owns: PhantomData,
            _not_send: PhantomData,
        };
        let (_, serial) = push_frame(installed.project(), true);
        installed.serial = Some(serial);
        Ok(installed)
    }

    fn project(&mut self) -> NonNull<World> {
        project(self.owner, self.world)
    }

    pub fn is_installed(&self) -> bool {
        self.serial.is_some()
    }

    /// Lend the owner to host code. While the world is bound this requires
    /// its frame to be the unborrowed top frame, and managed callbacks cannot
    /// borrow the world meanwhile, except through crossings `f` makes with
    /// [`cross_world`].
    pub fn with_owner<R>(&mut self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let Some(serial) = self.serial else {
            // SAFETY: no frame points into the owner while it is not
            // installed, so `&mut self` is its only access path.
            return Some(f(unsafe { self.owner.as_mut() }));
        };
        let lend = Lend::top(|frame| {
            (frame.serial == serial && frame.borrow == BorrowState::Unborrowed)
                .then_some(BorrowState::Host)
        })?;
        let _rebind = Rebind {
            lend,
            owner: self.owner,
            world: self.world,
        };
        // SAFETY: the frame is lent to this call, so no managed borrow of the
        // world is live; `_rebind` derives the frame pointer again from a fresh
        // borrow of the owner before the frame is lent to anyone else.
        Some(f(unsafe { self.owner.as_mut() }))
    }

    /// Unbind the world. Fails while its frame is borrowed or covered by a
    /// nested frame; succeeds at once when it is not installed.
    pub fn try_uninstall(&mut self) -> bool {
        let Some(serial) = self.serial else {
            return true;
        };
        let removed = FRAMES
            .try_with(|frames| {
                let mut frames = frames.borrow_mut();
                let removable = frames.last().is_some_and(|top| {
                    top.serial == serial && top.borrow == BorrowState::Unborrowed
                });
                if removable {
                    frames.pop();
                }
                removable
            })
            .unwrap_or(true);
        if removed {
            self.serial = None;
        }
        removed
    }

    /// Unbind the world and give the owner back. Returns `self` while its
    /// frame is borrowed or covered by a nested frame.
    pub fn into_owner(mut self) -> Result<Box<T>, Self> {
        if !self.try_uninstall() {
            return Err(self);
        }
        let owner = self.owner;
        std::mem::forget(self);
        // SAFETY: `owner` came from `Box::leak` in `install`, no frame points
        // into it once it is uninstalled, and forgetting `self` leaves the
        // returned box its only owner.
        Ok(unsafe { Box::from_raw(owner.as_ptr()) })
    }

    /// The owner, once it is no longer installed.
    pub fn owner(&self) -> Option<&T> {
        if self.serial.is_some() {
            return None;
        }
        // SAFETY: no frame points into the owner while it is not installed,
        // so the borrow of `self` covers every access.
        Some(unsafe { self.owner.as_ref() })
    }
}

impl<T> Drop for InstalledWorld<T> {
    fn drop(&mut self) {
        if !self.try_uninstall() {
            // A frame still lends this world. Leaking the owner keeps that
            // frame's pointer valid instead of leaving it dangling.
            return;
        }
        // SAFETY: `owner` came from `Box::leak` in `install`, is freed only
        // here, and no frame points into it once it is uninstalled.
        drop(unsafe { Box::from_raw(self.owner.as_ptr()) });
    }
}

fn project<T>(owner: NonNull<T>, world: fn(&mut T) -> &mut World) -> NonNull<World> {
    // SAFETY: `owner` is the live allocation an `InstalledWorld` owns, and no
    // reference into it is live while a frame pointer is derived from it.
    NonNull::from(world(unsafe { &mut *owner.as_ptr() }))
}

/// Ends a host lend of an installed world and rebinds its frame to a pointer
/// derived from a fresh borrow of the owner, also while unwinding.
struct Rebind<T> {
    lend: Lend,
    owner: NonNull<T>,
    world: fn(&mut T) -> &mut World,
}

impl<T> Drop for Rebind<T> {
    fn drop(&mut self) {
        let world = project(self.owner, self.world);
        let (depth, serial) = (self.lend.depth, self.lend.serial);
        let _ = FRAMES.try_with(|frames| {
            if let Some(frame) = frames
                .borrow_mut()
                .get_mut(depth)
                .filter(|frame| frame.serial == serial)
            {
                frame.world = world;
            }
        });
    }
}

/// Bind a boxed world as this thread's script world until
/// [`uninstall_owned_world`] frees it, and return its handle. Returns `None`
/// when a world is already bound on this thread.
pub fn install_owned_world(world: Box<World>) -> Option<u64> {
    let installed = InstalledWorld::install(world, |world| world).ok()?;
    let handle = installed.owner.as_ptr() as usize as u64;
    let replaced = OWNED_WORLD.with(|slot| slot.borrow_mut().replace(installed));
    drop(replaced);
    Some(handle)
}

/// Unbind and free the world [`install_owned_world`] returned `handle` for.
/// Refuses any other handle, and a world that is still borrowed.
pub fn uninstall_owned_world(handle: u64) -> bool {
    let removed = OWNED_WORLD.with(|slot| {
        let mut slot = slot.borrow_mut();
        let installed = slot
            .as_mut()
            .filter(|installed| installed.owner.as_ptr() as usize as u64 == handle)?;
        if installed.try_uninstall() {
            slot.take()
        } else {
            None
        }
    });
    let uninstalled = removed.is_some();
    drop(removed);
    uninstalled
}

#[cfg(test)]
#[path = "../tests/ffi/world_ptr/mod.rs"]
mod tests;
