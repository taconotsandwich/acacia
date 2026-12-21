//! Keeping focus where it may be while the tree changes under it.
//!
//! A modal scope that comes up takes focus and one that goes away hands it
//! back, a control that turns disabled lets go of it, and a canvas another one
//! covers stops answering for its window. None of these is a person moving
//! focus, so they are settled here: before each frame's input is routed, and
//! again once layout has placed what the frame opened.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UIActionModifiers;
use acacia_ui_layout::DirtyFlags;
use acacia_window::WindowId;

use crate::action_events::{UIActionSink, UIActionSource};
use crate::ecs_dom::UIWorldViews;
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::systems::action_modifiers;
use crate::systems::controls::{field_edit, is_within_disabled_control};
use crate::systems::inert::is_inert;
use crate::systems::layout::with_optional_resource;
use crate::systems::mount::routing_order;

use super::{
    FocusHandoff, UIFocusModality, UIFocusScopeFrame, active_trap, contains, default_focus, flush_field_commit,
    hand_focus, is_focusable, may_take, push_focus_change, seat_focus,
};

fn window_modifiers_for(world: &World, window: WindowId) -> UIActionModifiers {
    world
        .get_resource::<acacia_window::WindowInputFrames>()
        .and_then(|frames| frames.get(window).map(|input| action_modifiers(input.modifiers())))
        .unwrap_or(UIActionModifiers::EMPTY)
}

pub(crate) fn settle_focus_after_layout(world: &mut World) {
    settle(world);
    let order = routing_order(world);
    settle_owners(world, &order, &[]);
}

/// Settle every canvas's focus against the modal scopes it now has, before this
/// frame's input is routed.
///
/// A scope that has appeared takes focus and remembers where it took it from; a
/// scope that has gone away gives focus back there. Both are focus moves like
/// any other, so both are published as the blur and focus pair they are. The
/// same goes for the canvases mounted on a host a scope is up on.
pub fn settle(world: &mut World) {
    if !world.resources().contains::<UIDocumentStore>() {
        return;
    }
    let canvases: Vec<(Entity, WindowId, UIActionModifiers)> = {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return;
        };
        store
            .iter()
            .map(|(&entity, state)| {
                (
                    entity,
                    state.target_window,
                    window_modifiers_for(world, state.target_window),
                )
            })
            .collect()
    };
    let canvas_ids: Vec<Entity> = canvases.iter().map(|&(entity, _, _)| entity).collect();
    with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, stream_queue| {
        let mut stream = stream_queue.map(UIActionSink::new);
        for &(entity, _, modifiers) in &canvases {
            UIDocumentStore::with_instance_mut(world, entity, |world, state| {
                settle_state(world, state, stream.as_mut(), entity, modifiers);
            });
        }
        release_covered(world, stream.as_mut(), &canvas_ids, |window| {
            canvases
                .iter()
                .find(|&&(_, w, _)| w == window)
                .map_or(UIActionModifiers::EMPTY, |&(_, _, mods)| mods)
        });
        restore_uncovered(world, stream.as_mut(), &canvas_ids, |window| {
            canvases
                .iter()
                .find(|&&(_, w, _)| w == window)
                .map_or(UIActionModifiers::EMPTY, |&(_, _, mods)| mods)
        });
    });
}

/// Settle one canvas's focus against the modal scopes it now has.
///
/// The router settles every canvas before it routes, but a trap can also go
/// away part-way through a frame -- a popup the same frame's press closed -- and
/// focus belongs back where that trap took it from now rather than next frame.
/// Both callers want the same act, so both call the same one.
pub(crate) fn settle_state(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
) {
    let window = state.target_window;
    let Some(previous) = settle_traps(world, state) else {
        return;
    };
    let next = state.focused_node;
    flush_field_commit(world, state, stream.as_deref_mut(), canvas, window, modifiers);
    push_focus_change(
        world,
        state,
        stream,
        canvas,
        window,
        modifiers,
        previous.map(|node| UIActionSource::new(world, state, node)),
        next.map(|node| UIActionSource::new(world, state, node)),
    );
}

/// Let go of focus a control has since been disabled under, or that has since
/// turned inert, before the frame asks that control for anything.
///
/// Nothing inside a disabled control or an inert subtree takes input, so
/// nothing inside one keeps focus either. It is a blur with nowhere to go
/// rather than a focus move, so it is published as one.
pub fn drop_unfocusable(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: UIActionModifiers,
) {
    let Some(focused) = state.focused_node.filter(|&node| {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        is_within_disabled_control(view, node) || is_inert(view, node)
    }) else {
        return;
    };
    let source = UIActionSource::new(world, state, focused);
    field_edit::blur_field(world, state, focused);
    state.focused_node = None;
    state.logical_focus = None;
    state.pending_paste = None;
    state.mark_dirty_slot(world, focused, DirtyFlags::PAINT_DIRTY);
    flush_field_commit(world, state, stream.as_deref_mut(), canvas, window, modifiers);
    push_focus_change(world, state, stream, canvas, window, modifiers, Some(source), None);
}

/// Leave every window's focus on one canvas, blurring the others mounted on it.
///
/// Focus belongs to the window rather than to a canvas: the keys reach one
/// element at a time. The canvas a press moved focus onto keeps it, and where
/// no press did the canvas nearest the front does -- so focus seated by an
/// assistive client, or by a scope on a window nobody is touching, settles the
/// same way a press does.
pub fn settle_owners(world: &mut World, order: &[(WindowId, Vec<Entity>)], took: &[(WindowId, Entity)]) {
    if !world.resources().contains::<UIDocumentStore>() {
        return;
    }
    let modifiers_list: Vec<UIActionModifiers> = order
        .iter()
        .map(|(window, _)| window_modifiers_for(world, *window))
        .collect();
    with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, stream_queue| {
        let mut stream = stream_queue.map(UIActionSink::new);
        for ((window, canvases), modifiers) in order.iter().zip(modifiers_list) {
            let holder = took
                .iter()
                .find(|(other, _)| other == window)
                .map(|&(_, canvas)| canvas);
            settle_window_owner(world, stream.as_mut(), *window, canvases, holder, modifiers);
        }
    });
}

/// Leave one window's focus on `holder`, or failing that on the canvas nearest
/// the front already holding focus, blurring every other canvas on it.
///
/// A canvas a modal scope covers lets go of focus first, so the scope's own
/// canvas keeps what the scope seated however near the front the covered one
/// is drawn; and one nothing covers any more takes back what it let go of
/// where nothing else on the window holds focus.
pub fn settle_window_owner(
    world: &mut World,
    mut stream: Option<&mut UIActionSink<'_>>,
    window: WindowId,
    canvases: &[Entity],
    holder: Option<Entity>,
    modifiers: UIActionModifiers,
) {
    release_covered(world, stream.as_deref_mut(), canvases, |_| modifiers);
    let keeper = holder.or_else(|| {
        let store = world.get_resource::<UIDocumentStore>()?;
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
        UIDocumentStore::with_instance_mut(world, other, |world, state| {
            let Some(previous) = seat_focus(world, state, None, UIFocusModality::Programmatic) else {
                return;
            };
            flush_field_commit(world, state, stream.as_deref_mut(), other, window, modifiers);
            push_focus_change(
                world,
                state,
                stream.as_deref_mut(),
                other,
                window,
                modifiers,
                previous.map(|node| UIActionSource::new(world, state, node)),
                None,
            );
        });
    }
    restore_uncovered(world, stream, canvases, |_| modifiers);
}

/// Whether a modal scope up on a host of `canvas`, however far out, keeps the
/// window's keys from it: one the element it is mounted at is outside.
///
/// A modal scope owns the keys of its whole window, not only of its own
/// canvas, and a canvas mounted outside it is behind it as surely as the
/// host's own elements there are. One mounted inside it is part of it.
pub fn covered(world: &World, store: &UIDocumentStore, canvas: Entity) -> bool {
    let views = UIWorldViews::new(world);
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
        let view = views.tree(host);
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
    world: &mut World,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvases: &[Entity],
    modifiers: impl Fn(WindowId) -> UIActionModifiers,
) {
    for &canvas in canvases {
        let is_covered = world
            .get_resource::<UIDocumentStore>()
            .is_some_and(|store| covered(world, &store, canvas));
        if !is_covered {
            continue;
        }
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            let held = state.focused_node.map(|node| state.identify(node));
            let Some(previous) = hand_focus(
                world,
                state,
                None,
                UIFocusModality::Programmatic,
                FocusHandoff::SET_ASIDE,
            ) else {
                return;
            };
            if let (Some(mount), Some(held)) = (state.mount.as_mut(), held) {
                mount.covered_focus = Some(held);
            }
            let window = state.target_window;
            flush_field_commit(world, state, stream.as_deref_mut(), canvas, window, modifiers(window));
            push_focus_change(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                window,
                modifiers(window),
                previous.map(|node| UIActionSource::new(world, state, node)),
                None,
            );
        });
    }
}

/// Give each of `canvases` that nothing covers any more the focus a modal
/// scope took from it, where nothing on its window has taken focus since and
/// the element is still there to take it.
fn restore_uncovered(
    world: &mut World,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvases: &[Entity],
    modifiers: impl Fn(WindowId) -> UIActionModifiers,
) {
    for &canvas in canvases {
        let is_covered = world
            .get_resource::<UIDocumentStore>()
            .is_some_and(|store| covered(world, &store, canvas));
        if is_covered {
            continue;
        }
        let (held, window) = {
            let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
                continue;
            };
            let Some(state) = store.get_mut(canvas) else {
                continue;
            };
            let Some(held) = state.mount.as_mut().and_then(|mount| mount.covered_focus.take()) else {
                continue;
            };
            (held, state.target_window)
        };
        let taken = world.get_resource::<UIDocumentStore>().is_some_and(|store| {
            store.iter().any(|(_, other)| {
                other.target_window == window && (other.focused_node.is_some() || other.logical_focus.is_some())
            })
        });
        if taken {
            continue;
        }
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            let node = state.resolve(world, held).ok().filter(|&node| {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                is_focusable(view, node) && may_take(view, Some(node))
            });
            let Some(node) = node else {
                return;
            };
            let Some(previous) = hand_focus(
                world,
                state,
                Some(node),
                UIFocusModality::Programmatic,
                FocusHandoff::HANDED_BACK,
            ) else {
                return;
            };
            flush_field_commit(world, state, stream.as_deref_mut(), canvas, window, modifiers(window));
            push_focus_change(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                window,
                modifiers(window),
                previous.map(|node| UIActionSource::new(world, state, node)),
                Some(UIActionSource::new(world, state, node)),
            );
        });
    }
}

/// Move focus in and out of the modal scopes this canvas now has, reporting the
/// focus it replaced when focus moved.
fn settle_traps(world: &mut World, state: &mut MountedUIInstance) -> Option<Option<Entity>> {
    let trap = {
        let views = UIWorldViews::new(world);
        active_trap(views.tree(state))
    };
    // Leave every scope the trap is no longer inside, innermost first. The last
    // one left is the outermost, and its restore target is where focus was
    // before any of them took it.
    let mut restore = None;
    while let Some(frame) = state.focus_scopes.last().copied() {
        let kept = trap.is_some_and(|trap| {
            let views = UIWorldViews::new(world);
            contains(views.tree(state), frame.scope, trap)
        });
        if kept {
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
        let target = restore.filter(|&node| {
            let views = UIWorldViews::new(world);
            is_focusable(views.tree(state), node)
        });
        return hand_focus(
            world,
            state,
            target,
            UIFocusModality::Programmatic,
            FocusHandoff::HANDED_BACK,
        );
    };
    let entered = state.focus_scopes.last().map(|frame| frame.scope) != Some(trap);
    if entered {
        state.focus_scopes.push(UIFocusScopeFrame {
            scope: trap,
            restore: state.focused_node,
        });
    }
    let (settled, target, restored_some) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let settled = !entered
            && restore.is_none()
            && match state.focused_node {
                // Already holding something the trap owns and can still hold.
                Some(node) => contains(view, trap, node) && is_focusable(view, node),
                // Focus this canvas gave up belongs to whatever took it. A trap
                // owns the keys within its own canvas; it does not pull them back
                // off another canvas on the window, frame after frame.
                None => true,
            };
        let restored = restore
            .flatten()
            .filter(|&node| contains(view, trap, node) && is_focusable(view, node));
        let target = restored.or_else(|| default_focus(view, trap));
        (settled, target, restored.is_some())
    };
    if settled {
        return None;
    }
    // Coming back from a scope that was over this one lands where that scope
    // found focus; arriving at one for the first time lands where it says to,
    // setting aside what it took focus from until it hands focus back.
    let handoff = FocusHandoff {
        set_aside: entered,
        handed_back: restored_some,
    };
    hand_focus(world, state, target, UIFocusModality::Programmatic, handoff)
}
