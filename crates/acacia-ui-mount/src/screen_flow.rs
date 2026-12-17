//! Managed UI screen stack built above `acacia-input`'s `ContextStack`.
//!
//! Each window owns an ordered stack of screens. Pushing a screen captures
//! the currently focused control beneath it and seats initial focus on the
//! pushed screen; popping (or automatic `UI/Cancel` back navigation) restores
//! that focus cleanly. Replacing a screen swaps the top entry while preserving
//! the underlying focus target for when the replacement later pops.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_events::EngineEventQueue;
use acacia_ui_api::input_port::UIScreenContextClaim;
use acacia_ui_api::{UIActionModifiers, UIElementId, UIFocusDirection};
use acacia_ui_layout::DirtyFlags;
use acacia_window::{PRIMARY_WINDOW_ID, WindowId};

use crate::action_events::{UIActionSink, UIActionSource};
use crate::canvas::UICanvas;
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::systems::focus::order::focus_step;
use crate::systems::focus::{FocusHandoff, UIFocusModality, hand_focus, is_focusable, may_take, push_focus_change};

/// Configuration for pushing or replacing a screen on [`UIScreenStack`].
#[derive(Clone, Debug)]
pub struct UIScreenDescriptor {
    /// Mounted (or pending-mount) `UICanvas` entity acting as this screen.
    pub canvas: Entity,
    /// Modal screens block input to underlying screens and gameplay contexts.
    pub modal: bool,
    /// When `true`, unhandled `UI/Cancel` automatically pops this screen.
    pub cancel_pops: bool,
    /// Optional action map activated on `ContextStack` while this screen is on top/active.
    pub context_map: Option<String>,
    /// Optional priority bias relative to peer screens on the same window.
    pub priority: i32,
    /// Human-readable identifier forwarded to `ContextStack`.
    pub name: Option<String>,
    /// When `true`, pushing shows `UICanvas.visible` and popping/replacing hides the leaving canvas.
    pub manage_visibility: bool,
}

impl UIScreenDescriptor {
    /// Create a default modal, cancel-popping descriptor targeting `canvas`.
    pub fn new(canvas: Entity) -> Self {
        Self {
            canvas,
            modal: true,
            cancel_pops: true,
            context_map: None,
            priority: 0,
            name: None,
            manage_visibility: true,
        }
    }
}

/// Focus target remembered beneath a pushed screen so popping restores it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UISavedScreenFocus {
    pub canvas: Entity,
    pub element: UIElementId,
}

/// Active screen stack entry on one window.
#[derive(Clone, Debug)]
pub struct UIScreenEntry {
    pub id: u64,
    #[doc(hidden)]
    pub window: WindowId,
    pub canvas: Entity,
    #[doc(hidden)]
    pub modal: bool,
    #[doc(hidden)]
    pub cancel_pops: bool,
    #[doc(hidden)]
    pub context_map: Option<String>,
    #[doc(hidden)]
    pub priority: i32,
    #[doc(hidden)]
    pub name: String,
    #[doc(hidden)]
    pub manage_visibility: bool,
    #[doc(hidden)]
    pub restore_on_pop: Option<UISavedScreenFocus>,
    #[doc(hidden)]
    pub needs_initial_focus: bool,
}

/// Per-window screen stacks managing UI navigation depth, modal blocking, and focus restore.
#[derive(Debug, Default)]
pub struct UIScreenStack {
    next_id: u64,
    stacks: HashMap<WindowId, Vec<UIScreenEntry>>,
}

impl Resource for UIScreenStack {}

/// Shared virtual keyboard inset overrides (in layout pixels per window) written by
/// in-engine UI on-screen keyboard fallbacks cleanly without introducing input-to-mount cycles.
#[derive(Debug, Default)]
pub struct UIKeyboardInsets(pub HashMap<WindowId, f32>);

impl Resource for UIKeyboardInsets {}

impl UIScreenStack {
    #[doc(hidden)]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc(hidden)]
    pub fn stack(&self, window: WindowId) -> &[UIScreenEntry] {
        self.stacks.get(&window).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn top(&self, window: WindowId) -> Option<&UIScreenEntry> {
        self.stack(window).last()
    }

    pub fn depth(&self, window: WindowId) -> usize {
        self.stack(window).len()
    }

    #[doc(hidden)]
    pub fn has_modal(&self, window: WindowId) -> bool {
        self.stack(window).iter().any(|entry| entry.modal)
    }

    #[doc(hidden)]
    pub fn find_by_id(&self, id: u64) -> Option<&UIScreenEntry> {
        self.stacks.values().flatten().find(|entry| entry.id == id)
    }

    /// Context claims ordered bottom-to-top for publishing to `acacia-input`.
    #[doc(hidden)]
    pub fn claims_for_window(&self, window: WindowId) -> Vec<UIScreenContextClaim> {
        self.stack(window)
            .iter()
            .map(|entry| UIScreenContextClaim {
                screen_id: entry.id,
                priority: entry.priority,
                name: entry.name.clone(),
                map: entry.context_map.clone().unwrap_or_else(|| "UI".to_owned()),
                modal: entry.modal,
            })
            .collect()
    }

    /// Whether `canvas` sits beneath a higher `modal` screen on `window`.
    pub(crate) fn is_canvas_covered(&self, window: WindowId, canvas: Entity, store: &UIDocumentStore) -> bool {
        let stack = self.stack(window);
        let Some(modal_idx) = stack.iter().rposition(|entry| entry.modal) else {
            return false;
        };
        let active_roots = &stack[modal_idx..];
        let mut current = canvas;
        for _ in 0..=store.iter().count() {
            if active_roots.iter().any(|entry| entry.canvas == current) {
                return false;
            }
            let Some(host) = store.get(current).and_then(|st| st.mount.map(|m| m.target.host)) else {
                break;
            };
            current = host;
        }
        true
    }

    /// Push a screen onto `canvas`'s window stack, saving current focus on that window
    /// and seating initial focus onto the pushed screen.
    pub fn push_screen(world: &mut World, desc: UIScreenDescriptor) -> u64 {
        ensure_screen_stack(world);
        let window = resolve_canvas_window(world, desc.canvas);
        let saved_focus = capture_and_blur_window_focus(world, window, Some(desc.canvas));
        insert_screen_entry(world, window, desc, saved_focus)
    }

    /// Replace the topmost screen on `canvas`'s window (or push if stack is empty),
    /// carrying the underlying screen's saved focus onto the replacement.
    pub fn replace_screen(world: &mut World, desc: UIScreenDescriptor) -> u64 {
        ensure_screen_stack(world);
        let window = resolve_canvas_window(world, desc.canvas);
        let popped = {
            let stack = world.resource_mut::<UIScreenStack>();
            stack.stacks.get_mut(&window).and_then(Vec::pop)
        };
        let inherited_restore = match popped {
            Some(old) => {
                cleanup_leaving_screen(world, &old);
                old.restore_on_pop
            }
            None => capture_and_blur_window_focus(world, window, Some(desc.canvas)),
        };
        insert_screen_entry(world, window, desc, inherited_restore)
    }

    /// Pop the topmost screen from `window` and restore focus to whatever held focus before it.
    pub fn pop_screen(world: &mut World, window: WindowId) -> Option<UIScreenEntry> {
        let popped = world
            .get_resource_mut::<UIScreenStack>()
            .and_then(|stack| stack.stacks.get_mut(&window).and_then(Vec::pop))?;
        cleanup_leaving_screen(world, &popped);
        if let Some(saved) = popped.restore_on_pop {
            restore_saved_focus(world, window, saved);
        }
        Some(popped)
    }

    /// Pop the topmost screen on `window` only if `cancel_pops` is enabled on it.
    #[doc(hidden)]
    pub fn pop_if_cancel_allowed(world: &mut World, window: WindowId) -> Option<UIScreenEntry> {
        let allowed = world
            .get_resource::<UIScreenStack>()
            .is_some_and(|s| s.top(window).is_some_and(|entry| entry.cancel_pops));
        if allowed { Self::pop_screen(world, window) } else { None }
    }

    /// Seat initial focus on any pushed screens that were waiting to mount/lay out.
    #[doc(hidden)]
    pub fn seat_pending_initial_focus(world: &mut World) {
        let pending: Vec<(WindowId, u64, Entity, bool)> = {
            let Some(stack) = world.get_resource::<UIScreenStack>() else {
                return;
            };
            stack
                .stacks
                .iter()
                .flat_map(|(&window, entries)| {
                    entries
                        .iter()
                        .filter(|entry| entry.needs_initial_focus)
                        .map(move |entry| (window, entry.id, entry.canvas, entry.manage_visibility))
                })
                .collect()
        };
        for (window, id, canvas, manage_visibility) in pending {
            if manage_visibility {
                set_canvas_visibility(world, canvas, true);
            }
            if seat_screen_initial_focus(world, window, canvas)
                && let Some(stack) = world.get_resource_mut::<UIScreenStack>()
                && let Some(entries) = stack.stacks.get_mut(&window)
                && let Some(entry) = entries.iter_mut().find(|e| e.id == id)
            {
                entry.needs_initial_focus = false;
            }
        }
    }
}

fn ensure_screen_stack(world: &mut World) {
    if !world.resources().contains::<UIScreenStack>() {
        world.insert_resource(UIScreenStack::default());
    }
}

fn resolve_canvas_window(world: &World, canvas: Entity) -> WindowId {
    world
        .get_resource::<UIDocumentStore>()
        .and_then(|store| store.get(canvas).map(|st| st.target_window))
        .or_else(|| world.get_component::<UICanvas>(canvas).map(|c| c.target_window))
        .unwrap_or(PRIMARY_WINDOW_ID)
}

fn insert_screen_entry(
    world: &mut World,
    window: WindowId,
    desc: UIScreenDescriptor,
    restore_on_pop: Option<UISavedScreenFocus>,
) -> u64 {
    if desc.manage_visibility {
        set_canvas_visibility(world, desc.canvas, true);
    }
    let id = {
        let stack = world.resource_mut::<UIScreenStack>();
        stack.next_id += 1;
        let id = stack.next_id;
        let name = desc.name.unwrap_or_else(|| format!("ui.screen.{}.{id}", window.0));
        stack.stacks.entry(window).or_default().push(UIScreenEntry {
            id,
            window,
            canvas: desc.canvas,
            modal: desc.modal,
            cancel_pops: desc.cancel_pops,
            context_map: desc.context_map,
            priority: desc.priority,
            name,
            manage_visibility: desc.manage_visibility,
            restore_on_pop,
            needs_initial_focus: true,
        });
        id
    };
    if seat_screen_initial_focus(world, window, desc.canvas)
        && let Some(stack) = world.get_resource_mut::<UIScreenStack>()
        && let Some(entries) = stack.stacks.get_mut(&window)
        && let Some(entry) = entries.iter_mut().find(|e| e.id == id)
    {
        entry.needs_initial_focus = false;
    }
    id
}

fn cleanup_leaving_screen(world: &mut World, leaving: &UIScreenEntry) {
    if leaving.manage_visibility {
        set_canvas_visibility(world, leaving.canvas, false);
    }
    clear_canvas_focus(world, leaving.window, leaving.canvas, false);
}

fn set_canvas_visibility(world: &mut World, canvas: Entity, visible: bool) {
    if let Some(store) = world.get_resource_mut::<UIDocumentStore>()
        && let Some(state) = store.get_mut(canvas)
        && let Some(mut root) = state.live_node_mut(state.root())
    {
        root.set_visible(visible);
    }
}

fn capture_and_blur_window_focus(
    world: &mut World,
    window: WindowId,
    exclude_canvas: Option<Entity>,
) -> Option<UISavedScreenFocus> {
    let target = {
        let store = world.get_resource::<UIDocumentStore>()?;
        store.iter().find_map(|(&entity, state)| {
            if state.target_window == window && Some(entity) != exclude_canvas {
                state.focused_node.map(|node| (entity, state.identify(node)))
            } else {
                None
            }
        })
    }?;
    clear_canvas_focus(world, window, target.0, true);
    Some(UISavedScreenFocus {
        canvas: target.0,
        element: target.1,
    })
}

fn clear_canvas_focus(world: &mut World, window: WindowId, canvas: Entity, set_aside: bool) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let Some(state) = store.get_mut(canvas) else {
        return;
    };
    let handoff = if set_aside {
        FocusHandoff::SET_ASIDE
    } else {
        FocusHandoff::default()
    };
    let Some(previous) = hand_focus(state, None, UIFocusModality::Programmatic, handoff) else {
        return;
    };
    let mut stream_queue = resources.borrow_mut::<EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    crate::systems::focus::flush_field_commit(state, stream.as_mut(), canvas, window, UIActionModifiers::EMPTY);
    push_focus_change(
        state,
        stream.as_mut(),
        canvas,
        window,
        UIActionModifiers::EMPTY,
        previous.map(|node| UIActionSource::new(state, node)),
        None,
    );
    if let Some(mut root) = state.live_node_mut(state.root()) {
        root.mark_dirty(DirtyFlags::STYLE_DIRTY);
    }
}

fn restore_saved_focus(world: &mut World, window: WindowId, saved: UISavedScreenFocus) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let Some(state) = store.get_mut(saved.canvas) else {
        return;
    };
    let Ok(node) = state.resolve(saved.element) else {
        return;
    };
    if !(is_focusable(state.view(), node) && may_take(state.view(), Some(node))) {
        return;
    }
    let Some(previous) = hand_focus(
        state,
        Some(node),
        UIFocusModality::Programmatic,
        FocusHandoff::HANDED_BACK,
    ) else {
        return;
    };
    let mut stream_queue = resources.borrow_mut::<EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    crate::systems::focus::flush_field_commit(state, stream.as_mut(), saved.canvas, window, UIActionModifiers::EMPTY);
    push_focus_change(
        state,
        stream.as_mut(),
        saved.canvas,
        window,
        UIActionModifiers::EMPTY,
        previous.map(|prev| UIActionSource::new(state, prev)),
        Some(UIActionSource::new(state, node)),
    );
    if let Some(mut live) = state.live_node_mut(node) {
        live.mark_dirty(DirtyFlags::STYLE_DIRTY);
    }
}

fn find_default_focus(state: &MountedUIInstance) -> Option<u32> {
    let view = state.view();
    for live in view.live_nodes() {
        let node = live.index();
        if crate::systems::focus::has_autofocus(view, node) && is_focusable(view, node) && may_take(view, Some(node)) {
            return Some(node);
        }
    }
    focus_step(state, UIFocusDirection::Next).filter(|&n| is_focusable(view, n) && may_take(view, Some(n)))
}

fn seat_screen_initial_focus(world: &mut World, window: WindowId, canvas: Entity) -> bool {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return false;
    };
    let Some(state) = store.get_mut(canvas) else {
        return false;
    };
    if let Some(current) = state.focused_node
        && is_focusable(state.view(), current)
    {
        return true;
    }
    let Some(target) = find_default_focus(state) else {
        return false;
    };
    let Some(previous) = hand_focus(
        state,
        Some(target),
        UIFocusModality::Programmatic,
        FocusHandoff::default(),
    ) else {
        return false;
    };
    let mut stream_queue = resources.borrow_mut::<EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    crate::systems::focus::flush_field_commit(state, stream.as_mut(), canvas, window, UIActionModifiers::EMPTY);
    push_focus_change(
        state,
        stream.as_mut(),
        canvas,
        window,
        UIActionModifiers::EMPTY,
        previous.map(|prev| UIActionSource::new(state, prev)),
        Some(UIActionSource::new(state, target)),
    );
    if let Some(mut live) = state.live_node_mut(target) {
        live.mark_dirty(DirtyFlags::STYLE_DIRTY);
    }
    true
}
