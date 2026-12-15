//! Keeping focus where it may be while the tree changes under it.
//!
//! A modal scope that comes up takes focus and one that goes away hands it
//! back, a control that turns disabled lets go of it, and a canvas another one
//! covers stops answering for its window. None of these is a person moving
//! focus, so they are settled here: before each frame's input is routed, and
//! again once layout has placed what the frame opened.

use acacia_ecs::World;
use acacia_ui_api::UIActionModifiers;
use acacia_ui_layout::DirtyFlags;
use acacia_window::WindowId;

use crate::action_events::{UIActionSink, UIActionSource};
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::systems::action_modifiers;
use crate::systems::controls::{field_edit, is_within_disabled_control};
use crate::systems::inert::is_inert;
use crate::systems::mount::routing_order;

use super::{
    FocusHandoff, UIFocusModality, UIFocusScopeFrame, active_trap, contains, default_focus, flush_field_commit,
    hand_focus, is_focusable, may_take, push_focus_change, seat_focus,
};

pub(crate) fn settle_focus_after_layout(world: &mut World) {
    crate::screen_flow::UIScreenStack::seat_pending_initial_focus(world);
    settle(world);
    let order = routing_order(world);
    settle_owners(world, &order, &[]);
}

/// Whether `canvas` is covered either by a host modal focus trap or by a modal screen on `screens`.
pub fn covered_with_screens(
    store: &UIDocumentStore,
    screens: Option<&crate::screen_flow::UIScreenStack>,
    canvas: acacia_core::Entity,
) -> bool {
    if covered(store, canvas) {
        return true;
    }
    let Some(screens) = screens else {
        return false;
    };
    let Some(window) = store.get(canvas).map(|st| st.target_window) else {
        return false;
    };
    screens.is_canvas_covered(window, canvas, store)
}

/// Settle every canvas's focus against the modal scopes it now has, before this
/// frame's input is routed.
///
/// A scope that has appeared takes focus and remembers where it took it from; a
/// scope that has gone away gives focus back there. Both are focus moves like
/// any other, so both are published as the blur and focus pair they are. The
/// same goes for the canvases mounted on a host a scope is up on.
pub fn settle(world: &mut World) {
    let resources = world.resources();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UIActionSink::new);
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let frames = resources.borrow::<acacia_window::WindowInputFrames>();
    let modifiers = |window: WindowId| {
        frames
            .as_deref()
            .and_then(|frames| frames.get(window))
            .map_or(UIActionModifiers::EMPTY, |input| action_modifiers(input.modifiers()))
    };
    for (&entity, state) in store.iter_mut() {
        let modifiers = modifiers(state.target_window);
        settle_state(state, stream.as_mut(), entity, modifiers);
    }
    let canvases: Vec<acacia_core::Entity> = store.iter().map(|(&entity, _)| entity).collect();
    release_covered(&mut store, stream.as_mut(), &canvases, modifiers);
    restore_uncovered(&mut store, stream.as_mut(), &canvases, modifiers);
}

/// Settle one canvas's focus against the modal scopes it now has.
///
/// The router settles every canvas before it routes, but a trap can also go
/// away part-way through a frame -- a popup the same frame's press closed -- and
/// focus belongs back where that trap took it from now rather than next frame.
/// Both callers want the same act, so both call the same one.
pub(crate) fn settle_state(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: UIActionModifiers,
) {
    let window = state.target_window;
    let Some(previous) = settle_traps(state) else {
        return;
    };
    let next = state.focused_node;
    flush_field_commit(state, stream.as_deref_mut(), canvas, window, modifiers);
    push_focus_change(
        state,
        stream,
        canvas,
        window,
        modifiers,
        previous.map(|node| UIActionSource::new(state, node)),
        next.map(|node| UIActionSource::new(state, node)),
    );
}

/// Let go of focus a control has since been disabled under, or that has since
/// turned inert, before the frame asks that control for anything.
///
/// Nothing inside a disabled control or an inert subtree takes input, so
/// nothing inside one keeps focus either. It is a blur with nowhere to go
/// rather than a focus move, so it is published as one.
pub fn drop_unfocusable(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: UIActionModifiers,
) {
    let Some(focused) = state
        .focused_node
        .filter(|&node| is_within_disabled_control(state.view(), node) || is_inert(state.view(), node))
    else {
        return;
    };
    let source = UIActionSource::new(state, focused);
    field_edit::blur_field(state, focused);
    state.focused_node = None;
    state.logical_focus = None;
    state.pending_paste = None;
    if let Some(mut live) = state.live_node_mut(focused) {
        live.mark_dirty(DirtyFlags::PAINT_DIRTY);
    }
    flush_field_commit(state, stream.as_deref_mut(), canvas, window, modifiers);
    push_focus_change(state, stream, canvas, window, modifiers, Some(source), None);
}

/// Leave every window's focus on one canvas, blurring the others mounted on it.
///
/// Focus belongs to the window rather than to a canvas: the keys reach one
/// element at a time. The canvas a press moved focus onto keeps it, and where
/// no press did the canvas nearest the front does -- so focus seated by an
/// assistive client, or by a scope on a window nobody is touching, settles the
/// same way a press does.
pub fn settle_owners(
    world: &mut World,
    order: &[(WindowId, Vec<acacia_core::Entity>)],
    took: &[(WindowId, acacia_core::Entity)],
) {
    let resources = world.resources();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UIActionSink::new);
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let frames = resources.borrow::<acacia_window::WindowInputFrames>();
    for (window, canvases) in order {
        let modifiers = frames
            .as_deref()
            .and_then(|frames| frames.get(*window))
            .map_or(UIActionModifiers::EMPTY, |input| action_modifiers(input.modifiers()));
        let holder = took
            .iter()
            .find(|(other, _)| other == window)
            .map(|&(_, canvas)| canvas);
        settle_window_owner(&mut store, stream.as_mut(), *window, canvases, holder, modifiers);
    }
}

/// Leave one window's focus on `holder`, or failing that on the canvas nearest
/// the front already holding focus, blurring every other canvas on it.
///
/// A canvas a modal scope covers lets go of focus first, so the scope's own
/// canvas keeps what the scope seated however near the front the covered one
/// is drawn; and one nothing covers any more takes back what it let go of
/// where nothing else on the window holds focus.
pub fn settle_window_owner(
    store: &mut UIDocumentStore,
    mut stream: Option<&mut UIActionSink<'_>>,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    holder: Option<acacia_core::Entity>,
    modifiers: UIActionModifiers,
) {
    release_covered(store, stream.as_deref_mut(), canvases, |_| modifiers);
    let keeper = holder.or_else(|| {
        canvases.iter().copied().find(|&canvas| {
            store
                .get(canvas)
                .is_some_and(|state| state.focused_node.is_some() || state.logical_focus.is_some())
        })
    });
    for &other in canvases {
        if Some(other) == keeper {
            continue;
        }
        let Some(state) = store.get_mut(other) else {
            continue;
        };
        let Some(previous) = seat_focus(state, None, UIFocusModality::Programmatic) else {
            continue;
        };
        flush_field_commit(state, stream.as_deref_mut(), other, window, modifiers);
        push_focus_change(
            state,
            stream.as_deref_mut(),
            other,
            window,
            modifiers,
            previous.map(|node| UIActionSource::new(state, node)),
            None,
        );
    }
    restore_uncovered(store, stream, canvases, |_| modifiers);
}

/// Whether a modal scope up on a host of `canvas`, however far out, keeps the
/// window's keys from it: one the element it is mounted at is outside.
///
/// A modal scope owns the keys of its whole window, not only of its own
/// canvas, and a canvas mounted outside it is behind it as surely as the
/// host's own elements there are. One mounted inside it is part of it.
pub fn covered(store: &UIDocumentStore, canvas: acacia_core::Entity) -> bool {
    let mut current = canvas;
    // No chain of hosts is longer than there are canvases, whatever a cycle
    // of mounts says.
    for _ in 0..store.iter().count() {
        let Some(mount) = store.get(current).and_then(|state| state.mount) else {
            return false;
        };
        let Some(host) = store.get(mount.target.host) else {
            return false;
        };
        let view = host.view();
        let outside = |trap| {
            !mount
                .placement
                .is_some_and(|placement| contains(view, trap, placement.node))
        };
        if active_trap(view).is_some_and(outside) {
            return true;
        }
        current = mount.target.host;
    }
    false
}

/// Let go of the focus each of `canvases` that a modal scope covers holds,
/// remembering the element it was on.
///
/// The element is remembered by its identity rather than its place, so focus
/// never comes back onto whatever took that place while it was covered.
fn release_covered(
    store: &mut UIDocumentStore,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvases: &[acacia_core::Entity],
    modifiers: impl Fn(WindowId) -> UIActionModifiers,
) {
    for &canvas in canvases {
        if !covered(store, canvas) {
            continue;
        }
        let Some(state) = store.get_mut(canvas) else {
            continue;
        };
        let held = state.focused_node.map(|node| state.identify(node));
        let Some(previous) = hand_focus(state, None, UIFocusModality::Programmatic, FocusHandoff::SET_ASIDE) else {
            continue;
        };
        if let (Some(mount), Some(held)) = (state.mount.as_mut(), held) {
            mount.covered_focus = Some(held);
        }
        let window = state.target_window;
        flush_field_commit(state, stream.as_deref_mut(), canvas, window, modifiers(window));
        push_focus_change(
            state,
            stream.as_deref_mut(),
            canvas,
            window,
            modifiers(window),
            previous.map(|node| UIActionSource::new(state, node)),
            None,
        );
    }
}

/// Give each of `canvases` that nothing covers any more the focus a modal
/// scope took from it, where nothing on its window has taken focus since and
/// the element is still there to take it.
fn restore_uncovered(
    store: &mut UIDocumentStore,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvases: &[acacia_core::Entity],
    modifiers: impl Fn(WindowId) -> UIActionModifiers,
) {
    for &canvas in canvases {
        if covered(store, canvas) {
            continue;
        }
        let Some(state) = store.get_mut(canvas) else {
            continue;
        };
        let Some(held) = state.mount.as_mut().and_then(|mount| mount.covered_focus.take()) else {
            continue;
        };
        let window = state.target_window;
        let taken = store.iter().any(|(_, other)| {
            other.target_window == window && (other.focused_node.is_some() || other.logical_focus.is_some())
        });
        let Some(state) = store.get_mut(canvas).filter(|_| !taken) else {
            continue;
        };
        let Some(node) = state
            .resolve(held)
            .ok()
            .filter(|&node| is_focusable(state.view(), node) && may_take(state.view(), Some(node)))
        else {
            continue;
        };
        let Some(previous) = hand_focus(
            state,
            Some(node),
            UIFocusModality::Programmatic,
            FocusHandoff::HANDED_BACK,
        ) else {
            continue;
        };
        flush_field_commit(state, stream.as_deref_mut(), canvas, window, modifiers(window));
        push_focus_change(
            state,
            stream.as_deref_mut(),
            canvas,
            window,
            modifiers(window),
            previous.map(|node| UIActionSource::new(state, node)),
            Some(UIActionSource::new(state, node)),
        );
    }
}

/// Move focus in and out of the modal scopes this canvas now has, reporting the
/// focus it replaced when focus moved.
fn settle_traps(state: &mut MountedUIInstance) -> Option<Option<u32>> {
    let trap = active_trap(state.view());
    // Leave every scope the trap is no longer inside, innermost first. The last
    // one left is the outermost, and its restore target is where focus was
    // before any of them took it.
    let mut restore = None;
    while let Some(frame) = state.focus_scopes.last().copied() {
        if trap.is_some_and(|trap| contains(state.view(), frame.scope, trap)) {
            break;
        }
        state.focus_scopes.pop();
        restore = Some(frame.restore);
    }
    let Some(trap) = trap else {
        // Nothing traps focus now. Where a scope just went away, focus goes
        // back where it took it from, and where none did there is nothing to
        // settle at all.
        let restore = restore?;
        let target = restore.filter(|&node| is_focusable(state.view(), node));
        return hand_focus(state, target, UIFocusModality::Programmatic, FocusHandoff::HANDED_BACK);
    };
    let entered = state.focus_scopes.last().map(|frame| frame.scope) != Some(trap);
    if entered {
        state.focus_scopes.push(UIFocusScopeFrame {
            scope: trap,
            restore: state.focused_node,
        });
    }
    let settled = !entered
        && restore.is_none()
        && match state.focused_node {
            // Already holding something the trap owns and can still hold.
            Some(node) => contains(state.view(), trap, node) && is_focusable(state.view(), node),
            // Focus this canvas gave up belongs to whatever took it. A trap
            // owns the keys within its own canvas; it does not pull them back
            // off another canvas on the window, frame after frame.
            None => true,
        };
    if settled {
        return None;
    }
    // Coming back from a scope that was over this one lands where that scope
    // found focus; arriving at one for the first time lands where it says to,
    // setting aside what it took focus from until it hands focus back.
    let restored = restore
        .flatten()
        .filter(|&node| contains(state.view(), trap, node) && is_focusable(state.view(), node));
    let target = restored.or_else(|| default_focus(state.view(), trap));
    let handoff = FocusHandoff {
        set_aside: entered,
        handed_back: restored.is_some(),
    };
    hand_focus(state, target, UIFocusModality::Programmatic, handoff)
}
