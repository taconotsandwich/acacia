//! Who may hold keyboard focus, and what keeps hold of it.
//!
//! Focus is one element per window rather than one per canvas. Keys are a
//! single application-wide fact, so the element they reach is a single answer:
//! the canvases on a window compete for focus instead of each keeping one of
//! their own, and the canvas that took it last is the one that has it.
//!
//! What may hold it is authored. `focusable` states it outright, `tab-index`
//! implies it, and an enabled native control has it without being asked. A
//! subtree written as a `focus-scope` groups what is inside it: `default-focus`
//! names the element the scope starts on, and a scope written `modal` keeps
//! focus inside itself for as long as it is there, off every canvas mounted
//! outside it as well, handing focus back to wherever it took it from once it
//! goes away.
//!
//! How focus arrived is a fact of its own, kept apart from where focus is. A
//! ring belongs to focus a person navigated to rather than to focus a pointer
//! put somewhere, so the two are never the same field.

use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiOptionElementId};

use super::publish::push_focus_change;
use super::reduce::FocusHandoff;
use super::*;

/// Whether an element takes keyboard focus at all.
const FOCUSABLE: &str = "focusable";

/// Where an element sits in the authored order.
const TAB_INDEX: &str = "tab-index";

/// The element a scope starts focus on.
const DEFAULT_FOCUS: &str = "default-focus";

/// The subtree that is a focus scope of its own.
const FOCUS_SCOPE: &str = "focus-scope";

/// What moved focus to where it is.
///
/// Focus and the reason for it are separate facts: `:focus` follows the first,
/// a focus ring follows the second, and an element focused by a press is
/// focused without being navigated to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiFocusModality {
    /// A pointer press seated it.
    Pointer,
    /// A key moved it.
    Keyboard,
    /// Code, a focus scope, or an assistive client asked for it.
    #[default]
    Programmatic,
}

/// What a focus scope does with the focus inside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiFocusScopeKind {
    /// Focus may leave it for anything outside.
    #[default]
    Normal,
    /// Focus may not leave it while it is there.
    Modal,
}

/// A modal scope focus has been moved into, and where to give focus back when
/// that scope goes away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiFocusScopeFrame {
    /// The scope's element.
    pub scope: u32,
    /// The element focus was on when the scope took it, if any.
    pub restore: Option<u32>,
}

/// Whether `node` may hold keyboard focus.
///
/// An author states it with `focusable`; failing that an element that names its
/// place in the tab order is asking for focus, and so is every enabled native
/// control. Nothing inside a disabled control takes focus whatever it states.
pub(crate) fn is_focusable(view: MountedDom<'_>, node: u32) -> bool {
    if (node as usize) >= view.len()
        || !shown(view, node)
        || !controls::panels::shown(view, node)
        || !controls::split::shown(view, node)
        || is_within_disabled_control(view, node)
    {
        return false;
    }
    match boolean(view, node, FOCUSABLE) {
        Some(stated) => stated,
        None => {
            tab_index(view, node).is_some()
                || view.nodes[node as usize].item_depth.is_some()
                || (view.nodes[node as usize].item_key.is_some()
                    && view.parent(node).is_some_and(|parent| {
                        matches!(view.node(parent).tag.as_str(), "list-view" | "table-view")
                    }))
                || (view.node(node).tag == "table-column"
                    && matches!(view.value(node, "sortable"), Some("" | "true")))
                || control_kind(view, node).is_some_and(|kind| kind != ControlKind::Option)
        }
    }
}

/// Whether the author wrote `node` to take no focus, with `focusable="false"`.
pub(crate) fn written_unfocusable(view: MountedDom<'_>, node: u32) -> bool {
    (node as usize) < view.len() && boolean(view, node, FOCUSABLE) == Some(false)
}

/// Where `node` sits in the authored tab order, when it names a place.
///
/// A negative order is focusable without being reachable by tabbing, which is
/// how an element only a pointer or a scope's default focus should reach is
/// written.
pub(crate) fn tab_index(view: MountedDom<'_>, node: u32) -> Option<i32> {
    view.value(node, TAB_INDEX)?.trim().parse().ok()
}

/// What kind of scope `node` is written as, when it is written as one. A value
/// the closed set does not name is not a scope at all.
pub(crate) fn scope_kind(view: MountedDom<'_>, node: u32) -> Option<UiFocusScopeKind> {
    match view.value(node, FOCUS_SCOPE)?.trim() {
        "" | "normal" => Some(UiFocusScopeKind::Normal),
        "modal" => Some(UiFocusScopeKind::Modal),
        _ => None,
    }
}

/// The element a scope starts focus on: the first focusable element inside it
/// that says so, or failing that the first focusable element inside it at all.
pub(crate) fn default_focus(view: MountedDom<'_>, scope: u32) -> Option<u32> {
    let mut fallback = None;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        if is_focusable(view, node) {
            if boolean(view, node, DEFAULT_FOCUS).unwrap_or(false) {
                return Some(node);
            }
            fallback = fallback.or(Some(node));
        }
        stack.extend(view.children(node).iter().rev().copied());
    }
    fallback
}

/// The modal scope nothing outside may take focus from.
///
/// A modal popup that is open outranks every authored scope, because it was
/// opened over the document rather than written into it, and the last one
/// opened outranks the ones under it. Failing that the innermost written scope
/// holds focus: a dialog opened over a dialog owns the keys. Where several nest
/// inside no other, the last one written owns them, so the answer never depends
/// on the order a search happened to walk.
pub(crate) fn active_trap(view: MountedDom<'_>) -> Option<u32> {
    // A modal popup is over everything it was opened from, a modal scope
    // included, so the last one opened owns the keys whatever the document
    // says about the boxes underneath it. It is the same trap either way: what
    // makes a subtree own focus is that it is modal and up, and a popup that
    // is open is up wherever it was written.
    if let Some(popup) = view.modal_popups().rev().find(|&node| shown(view, node)) {
        return Some(popup);
    }
    let mut trapped: Option<(usize, u32)> = None;
    for node in 0..view.len() as u32 {
        if scope_kind(view, node) != Some(UiFocusScopeKind::Modal) || !shown(view, node) {
            continue;
        }
        let ranked = (depth(view, node), node);
        if trapped.is_none_or(|current| ranked >= current) {
            trapped = Some(ranked);
        }
    }
    trapped.map(|(_, node)| node)
}

/// Whether focus may move to `target` on this canvas.
///
/// A modal scope keeps focus inside itself, so a press that lands anywhere else
/// moves focus nowhere -- not even to nothing.
pub(crate) fn may_take(view: MountedDom<'_>, target: Option<u32>) -> bool {
    match active_trap(view) {
        Some(trap) => target.is_some_and(|node| contains(view, trap, node)),
        None => true,
    }
}

/// Whether `node` is `ancestor` or sits somewhere under it.
pub(crate) fn contains(view: MountedDom<'_>, ancestor: u32, node: u32) -> bool {
    if (node as usize) >= view.len() || (ancestor as usize) >= view.len() {
        return false;
    }
    let mut current = Some(node);
    while let Some(idx) = current {
        if idx == ancestor {
            return true;
        }
        current = view.parent(idx);
    }
    false
}

/// Settle every canvas's focus against the modal scopes it now has, before this
/// frame's input is routed.
///
/// A scope that has appeared takes focus and remembers where it took it from; a
/// scope that has gone away gives focus back there. Both are focus moves like
/// any other, so both are published as the blur and focus pair they are. The
/// same goes for the canvases mounted on a host a scope is up on.
pub(super) fn settle(world: &mut World) {
    let resources = world.resources();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    let frames = resources.borrow::<acacia_window::WindowInputFrames>();
    let modifiers = |window: WindowId| {
        frames
            .as_deref()
            .and_then(|frames| frames.get(window))
            .map_or(UiActionModifiers::EMPTY, super::keyboard::modifiers)
    };
    for (&entity, state) in store.iter_mut() {
        let modifiers = modifiers(state.target_window);
        settle_state(state, stream.as_deref_mut(), entity, modifiers);
    }
    let canvases: Vec<acacia_core::Entity> = store.iter().map(|(&entity, _)| entity).collect();
    release_covered(&mut store, stream.as_deref_mut(), &canvases, modifiers);
    restore_uncovered(&mut store, stream.as_deref_mut(), &canvases, modifiers);
}

/// Settle one canvas's focus against the modal scopes it now has.
///
/// The router settles every canvas before it routes, but a trap can also go
/// away part-way through a frame -- a popup the same frame's press closed -- and
/// focus belongs back where that trap took it from now rather than next frame.
/// Both callers want the same act, so both call the same one.
pub(crate) fn settle_state(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    modifiers: UiActionModifiers,
) {
    let window = state.target_window;
    let Some(previous) = settle_traps(state) else {
        return;
    };
    let next = state.focused_node;
    push_focus_change(
        stream,
        canvas,
        window,
        modifiers,
        previous.map(|node| UiActionSource::new(state, node)),
        next.map(|node| UiActionSource::new(state, node)),
    );
}

/// Let go of focus a control has since been disabled under, before the frame
/// asks that control for anything.
///
/// Nothing inside a disabled control takes input, so nothing inside one keeps
/// focus either. It is a blur with nowhere to go rather than a focus move, so
/// it is published as one.
pub(super) fn drop_disabled(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: UiActionModifiers,
) {
    let Some(focused) = state
        .focused_node
        .filter(|&node| is_within_disabled_control(state.view(), node))
    else {
        return;
    };
    let source = UiActionSource::new(state, focused);
    text_edit::blur_field(state, focused);
    state.focused_node = None;
    state.logical_focus = None;
    state.pending_paste = None;
    state.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
    push_ui_event(
        stream,
        canvas,
        source,
        window,
        UiEventId::Focus.at(UiEventPhase::End),
        modifiers,
        UiActionPayloadData::Focus(UiOptionElementId::none()),
    );
}

/// Leave every window's focus on one canvas, blurring the others mounted on it.
///
/// Focus belongs to the window rather than to a canvas: the keys reach one
/// element at a time. The canvas a press moved focus onto keeps it, and where
/// no press did the canvas nearest the front does -- so focus seated by an
/// assistive client, or by a scope on a window nobody is touching, settles the
/// same way a press does.
pub(super) fn settle_owners(
    world: &mut World,
    order: &[(WindowId, Vec<acacia_core::Entity>)],
    took: &[(WindowId, acacia_core::Entity)],
) {
    let resources = world.resources();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    let frames = resources.borrow::<acacia_window::WindowInputFrames>();
    for (window, canvases) in order {
        let modifiers = frames
            .as_deref()
            .and_then(|frames| frames.get(*window))
            .map_or(UiActionModifiers::EMPTY, super::keyboard::modifiers);
        let holder = took
            .iter()
            .find(|(other, _)| other == window)
            .map(|&(_, canvas)| canvas);
        settle_window_owner(
            &mut store,
            stream.as_deref_mut(),
            *window,
            canvases,
            holder,
            modifiers,
        );
    }
}

/// Leave one window's focus on `holder`, or failing that on the canvas nearest
/// the front already holding focus, blurring every other canvas on it.
///
/// A canvas a modal scope covers lets go of focus first, so the scope's own
/// canvas keeps what the scope seated however near the front the covered one
/// is drawn; and one nothing covers any more takes back what it let go of
/// where nothing else on the window holds focus.
pub(super) fn settle_window_owner(
    store: &mut UiDocumentStore,
    mut stream: Option<&mut UiActionStream>,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    holder: Option<acacia_core::Entity>,
    modifiers: UiActionModifiers,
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
        let Some(previous) = reduce::seat_focus(state, None, UiFocusModality::Programmatic) else {
            continue;
        };
        push_focus_change(
            stream.as_deref_mut(),
            other,
            window,
            modifiers,
            previous.map(|node| UiActionSource::new(state, node)),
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
pub(super) fn covered(store: &UiDocumentStore, canvas: acacia_core::Entity) -> bool {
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
    store: &mut UiDocumentStore,
    mut stream: Option<&mut UiActionStream>,
    canvases: &[acacia_core::Entity],
    modifiers: impl Fn(WindowId) -> UiActionModifiers,
) {
    for &canvas in canvases {
        if !covered(store, canvas) {
            continue;
        }
        let Some(state) = store.get_mut(canvas) else {
            continue;
        };
        let held = state.focused_node.map(|node| state.identify(node));
        let Some(previous) = reduce::hand_focus(
            state,
            None,
            UiFocusModality::Programmatic,
            FocusHandoff::SET_ASIDE,
        ) else {
            continue;
        };
        if let (Some(mount), Some(held)) = (state.mount.as_mut(), held) {
            mount.covered_focus = Some(held);
        }
        let window = state.target_window;
        push_focus_change(
            stream.as_deref_mut(),
            canvas,
            window,
            modifiers(window),
            previous.map(|node| UiActionSource::new(state, node)),
            None,
        );
    }
}

/// Give each of `canvases` that nothing covers any more the focus a modal
/// scope took from it, where nothing on its window has taken focus since and
/// the element is still there to take it.
fn restore_uncovered(
    store: &mut UiDocumentStore,
    mut stream: Option<&mut UiActionStream>,
    canvases: &[acacia_core::Entity],
    modifiers: impl Fn(WindowId) -> UiActionModifiers,
) {
    for &canvas in canvases {
        if covered(store, canvas) {
            continue;
        }
        let Some(state) = store.get_mut(canvas) else {
            continue;
        };
        let Some(held) = state
            .mount
            .as_mut()
            .and_then(|mount| mount.covered_focus.take())
        else {
            continue;
        };
        let window = state.target_window;
        let taken = store.iter().any(|(_, other)| {
            other.target_window == window
                && (other.focused_node.is_some() || other.logical_focus.is_some())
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
        let Some(previous) = reduce::hand_focus(
            state,
            Some(node),
            UiFocusModality::Programmatic,
            FocusHandoff::HANDED_BACK,
        ) else {
            continue;
        };
        push_focus_change(
            stream.as_deref_mut(),
            canvas,
            window,
            modifiers(window),
            previous.map(|node| UiActionSource::new(state, node)),
            Some(UiActionSource::new(state, node)),
        );
    }
}

/// Move focus in and out of the modal scopes this canvas now has, reporting the
/// focus it replaced when focus moved.
fn settle_traps(state: &mut MountedUiInstance) -> Option<Option<u32>> {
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
        return reduce::hand_focus(
            state,
            target,
            UiFocusModality::Programmatic,
            FocusHandoff::HANDED_BACK,
        );
    };
    let entered = state.focus_scopes.last().map(|frame| frame.scope) != Some(trap);
    if entered {
        state.focus_scopes.push(UiFocusScopeFrame {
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
    reduce::hand_focus(state, target, UiFocusModality::Programmatic, handoff)
}

/// Whether `node` is on screen at all.
///
/// A dialog an author has hidden rather than unmounted is not up, so it neither
/// takes focus nor keeps anything else from taking it. The runtime's own hidden
/// gate resolves to `display: none`, so this one answer covers both.
pub(super) fn shown(view: MountedDom<'_>, node: u32) -> bool {
    if view.style(node).visibility == Visibility::Hidden {
        return false;
    }
    let mut current = Some(node);
    while let Some(idx) = current {
        if view.style(idx).display == Display::None {
            return false;
        }
        current = view.parent(idx);
    }
    true
}

/// How far `node` sits below the root.
fn depth(view: MountedDom<'_>, node: u32) -> usize {
    let mut depth = 0;
    let mut current = view.parent(node);
    while let Some(idx) = current {
        depth += 1;
        current = view.parent(idx);
    }
    depth
}

/// Whether `node` states a boolean attribute. A bare attribute is on, the way
/// `disabled` is, and only an explicit `false` turns one off.
fn boolean(view: MountedDom<'_>, node: u32, name: &str) -> Option<bool> {
    Some(view.value(node, name)?.trim() != "false")
}
