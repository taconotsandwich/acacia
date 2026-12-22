//! Who may hold keyboard focus, and what keeps hold of it.
//!
//! Focus is one element per window rather than one per canvas. Keys are a
//! single application-wide fact, so the element they reach is a single answer:
//! the canvases on a window compete for focus instead of each keeping one of
//! their own, and the canvas that took it last is the one that has it.
//!
//! What may hold it is authored. `tabindex` states it outright (and implies
//! focusability), `acacia-focusable="false"` excludes an otherwise focusable
//! element, and an enabled native control has it without being asked. A
//! subtree written as an `acacia-focus-scope` groups what is inside it:
//! `autofocus` names the element the scope starts on, and a scope written `modal` keeps
//! focus inside itself for as long as it is there, off every canvas mounted
//! outside it as well, handing focus back to wherever it took it from, on any
//! canvas of the window, once it goes away. An open modal popup is such a scope,
//! and keeps focus off every canvas behind it.
//!
//! How focus arrived is a fact of its own, kept apart from where focus is. A
//! ring belongs to focus a person navigated to rather than to focus a pointer
//! put somewhere, so the two are never the same field.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::entity_to_u64;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIEventId, UIEventKey, UIEventPhase, UIPropertyId, UIValue,
};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{Display, Visibility};

use crate::action_events::{UIActionSink, UIActionSource};
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;
use crate::mounted::interaction::FieldCommit;

use super::controls::{self, ControlKind, control_kind, field_edit, is_within_disabled_control};
use super::push_ui_event;

pub mod order;
pub mod settle;

/// Whether an element refuses keyboard focus (`acacia-focusable="false"`).
const FOCUSABLE: &str = "acacia-focusable";

/// Where an element sits in the authored order.
const TAB_INDEX: &str = "tabindex";

/// The element a scope starts focus on.
const DEFAULT_FOCUS: &str = "autofocus";

/// The subtree that is a focus scope of its own.
const FOCUS_SCOPE: &str = "acacia-focus-scope";

/// What moved focus to where it is.
///
/// Focus and the reason for it are separate facts: `:focus` follows the first,
/// a focus ring follows the second, and an element focused by a press is
/// focused without being navigated to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UIFocusModality {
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
pub enum UIFocusScopeKind {
    /// Focus may leave it for anything outside.
    #[default]
    Normal,
    /// Focus may not leave it while it is there.
    Modal,
}

/// A modal scope focus has been moved into, and where to give focus back when
/// that scope goes away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIFocusScopeFrame {
    /// The scope's element.
    pub scope: Entity,
    /// The element focus was on when the scope took it, if any.
    pub restore: Option<Entity>,
}

/// Whether `node` may hold keyboard focus.
///
/// An author refuses it with `acacia-focusable="false"`; otherwise an element
/// that names its place in the tab order (`tabindex`) is asking for focus, and
/// so is every enabled native control. Nothing inside a disabled control or an
/// inert subtree takes focus whatever it states.
pub fn is_focusable(view: UITreeView<'_, '_>, node: Entity) -> bool {
    if !view.is_live(node) {
        return false;
    }
    if !shown(view, node)
        || !controls::panels::shown(view, node)
        || !controls::split::shown(view, node)
        || is_within_disabled_control(view, node)
        || super::inert::is_inert(view, node)
        || view.value(node, FOCUSABLE).is_some_and(|v| v.trim() == "false")
    {
        return false;
    }
    tab_index(view, node).is_some()
        || view.item_depth(node).is_some()
        || (view.item_key(node).is_some()
            && view
                .parent(node)
                .is_some_and(|parent| matches!(view.tag(parent), "acacia-list-view" | "table")))
        || (view.tag(node) == "th" && matches!(view.value(node, "acacia-sortable"), Some("" | "true")))
        || control_kind(view, node).is_some_and(|kind| kind != ControlKind::Option)
        || controls::is_link(view, node)
}

/// Whether the author wrote `node` to take no focus, with `acacia-focusable="false"`.
pub fn written_unfocusable(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.is_live(node) && view.value(node, FOCUSABLE).is_some_and(|v| v.trim() == "false")
}

/// Where `node` sits in the authored tab order, when it names a place.
///
/// A negative order is focusable without being reachable by tabbing, which is
/// how an element only a pointer or a scope's default focus should reach is
/// written.
pub(crate) fn tab_index(view: UITreeView<'_, '_>, node: Entity) -> Option<i32> {
    view.value(node, TAB_INDEX)?.trim().parse().ok()
}

/// What kind of scope `node` is written as, when it is written as one. A value
/// the closed set does not name is not a scope at all.
pub(crate) fn scope_kind(view: UITreeView<'_, '_>, node: Entity) -> Option<UIFocusScopeKind> {
    match view.value(node, FOCUS_SCOPE)?.trim() {
        "" | "normal" => Some(UIFocusScopeKind::Normal),
        "modal" => Some(UIFocusScopeKind::Modal),
        _ => None,
    }
}

/// The element a scope starts focus on: the first focusable element inside it
/// that says so, or failing that the first focusable element inside it at all.
/// Whether `node` carries the `autofocus` attribute (any value except `"false"`).
pub(crate) fn has_autofocus(view: UITreeView<'_, '_>, node: Entity) -> bool {
    boolean(view, node, DEFAULT_FOCUS).unwrap_or(false)
}

pub(crate) fn default_focus(view: UITreeView<'_, '_>, scope: Entity) -> Option<Entity> {
    let mut fallback = None;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        if is_focusable(view, node) {
            if has_autofocus(view, node) {
                return Some(node);
            }
            fallback = fallback.or(Some(node));
        }
        stack.extend(view.children(node).iter().rev().copied());
    }
    fallback
}

/// The topmost visible modal popup, shared by focus and accessibility.
pub(crate) fn modal_popup(view: UITreeView<'_, '_>) -> Option<Entity> {
    view.modal_popups().rev().find(|&node| shown(view, node))
}

/// The modal scope nothing outside may take focus from.
///
/// A modal popup that is open outranks every authored scope, because it was
/// opened over the document rather than written into it, and the last one
/// opened outranks the ones under it. Failing that the innermost written scope
/// holds focus: a dialog opened over a dialog owns the keys. Where several nest
/// inside no other, the last one written owns them, so the answer never depends
/// on the order a search happened to walk.
pub fn active_trap(view: UITreeView<'_, '_>) -> Option<Entity> {
    // A modal popup is over everything it was opened from, a modal scope
    // included, so the last one opened owns the keys whatever the document
    // says about the boxes underneath it. It is the same trap either way: what
    // makes a subtree own focus is that it is modal and up, and a popup that
    // is open is up wherever it was written.
    if let Some(popup) = modal_popup(view) {
        return Some(popup);
    }
    let mut trapped: Option<(usize, usize, Entity)> = None;
    for (order, node) in view.pre_order().enumerate() {
        if scope_kind(view, node) != Some(UIFocusScopeKind::Modal) || !shown(view, node) {
            continue;
        }
        let ranked = (depth(view, node), order);
        if trapped.is_none_or(|(d, o, _)| ranked >= (d, o)) {
            trapped = Some((ranked.0, ranked.1, node));
        }
    }
    trapped.map(|(_, _, node)| node)
}

/// Whether focus may move to `target` on this canvas.
///
/// A modal scope keeps focus inside itself, so a press that lands anywhere else
/// moves focus nowhere -- not even to nothing.
pub fn may_take(view: UITreeView<'_, '_>, target: Option<Entity>) -> bool {
    match active_trap(view) {
        Some(trap) => target.is_some_and(|node| contains(view, trap, node)),
        None => true,
    }
}

/// Whether `node` is `ancestor` or sits somewhere under it.
pub fn contains(view: UITreeView<'_, '_>, ancestor: Entity, node: Entity) -> bool {
    if !view.is_live(node) || !view.is_live(ancestor) {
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

/// The element focus settles on when the interaction started at `from`: the
/// nearest one able to hold focus, so a press inside a control's part focuses
/// the control rather than the part, and a press on decoration inside a
/// focusable panel focuses the panel.
pub fn focus_target(view: UITreeView<'_, '_>, from: Entity) -> Option<Entity> {
    let mut current = Some(from);
    while let Some(node) = current {
        if is_focusable(view, node) {
            return Some(node);
        }
        current = view.parent(node);
    }
    None
}

/// What a focus move keeps of the selections on either side of it.
///
/// Slint's text input keeps its selection and caret through focus a popup
/// takes and hands back. A modal scope is that popup here: the field it takes
/// focus from is set aside, and the field it hands focus back to finds its
/// selection and caret where it left them. Any other move clears both, so a
/// field focused anew starts with nothing selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FocusHandoff {
    /// The field focus leaves is set aside for a scope that hands it back.
    pub(crate) set_aside: bool,
    /// The field focus lands on is one a scope handed it back to.
    pub(crate) handed_back: bool,
}

impl FocusHandoff {
    /// Focus leaves for a scope that hands it back.
    pub(crate) const SET_ASIDE: Self = Self {
        set_aside: true,
        handed_back: false,
    };
    /// Focus comes back from a scope that took it.
    pub(crate) const HANDED_BACK: Self = Self {
        set_aside: false,
        handed_back: true,
    };
}

/// Seat keyboard focus on `target`, or clear it with `None`, as a new focus:
/// nothing stays selected in the field focus leaves, and the field it lands
/// on starts with nothing selected.
pub fn seat_focus(
    world: &mut World,
    state: &mut MountedUIInstance,
    target: Option<Entity>,
    modality: UIFocusModality,
) -> Option<Option<Entity>> {
    hand_focus(world, state, target, modality, FocusHandoff::default())
}

/// Seat keyboard focus on `target`, or clear it with `None`, keeping what
/// `handoff` says of the selections on either side.
///
/// Reports the focus it replaced when focus actually moved, so a caller
/// publishes one blur and one focus per move rather than one per frame. An open
/// composition belongs to the control that was focused, so it is closed here.
///
/// `modality` records what moved focus, which is what tells focus a person
/// navigated to from focus a pointer put somewhere. Whether focus may move
/// here at all is the caller's question: `may_take` answers it for an
/// interaction, while a scope settling its own focus is never refused.
pub(crate) fn hand_focus(
    world: &mut World,
    state: &mut MountedUIInstance,
    target: Option<Entity>,
    modality: UIFocusModality,
    handoff: FocusHandoff,
) -> Option<Option<Entity>> {
    let logical = target.and_then(|node| state.collection_focus_at(world, node));
    let logical_changed = state.logical_focus != logical;
    state.logical_focus = logical;
    if state.focused_node == target {
        return logical_changed.then_some(target);
    }
    state.focus_modality = modality;
    // A commit no caller published went with the focus move that made it,
    // unpublished like that move's blur.
    state.pending_field_commit = None;
    if let Some(previous) = state.focused_node {
        // Whatever was being typed there is finished, and nothing stays
        // selected in a field that is not focused unless focus is coming back
        // to it; coming back to it later starts a transaction of its own.
        if handoff.set_aside {
            field_edit::set_aside_field(world, state, previous);
        } else {
            field_edit::blur_field(world, state, previous);
        }
        state.mark_dirty_slot(world, previous, DirtyFlags::PAINT_DIRTY);
    }
    // A control that gains focus anew starts with nothing selected and waiting
    // for nothing; whatever seats the caret afterwards -- the press that
    // focused it, or a caret write -- places it.
    state.pending_paste = None;
    if let Some(next) = target {
        if handoff.handed_back {
            field_edit::resume_field(world, state, next);
        } else {
            field_edit::blur_field(world, state, next);
        }
        field_edit::capture_focused_commit(world, state, next);
        state.mark_dirty_slot(world, next, DirtyFlags::PAINT_DIRTY);
    }
    let previous = state.focused_node;
    state.focused_node = target;
    // Focus anything but a pointer seated is always worth advertising:
    // whoever moved it cannot see where it went. Focus a pointer seated is
    // not, because the press said where -- except on a control that is about
    // to receive typed characters, which has to show where they will go.
    state.focus_visible = target.is_some_and(|node| {
        if modality != UIFocusModality::Pointer {
            return true;
        }
        let views = UIWorldViews::new(world);
        control_kind(views.tree(state), node) == Some(ControlKind::TextInput)
    });
    Some(previous)
}

/// Publish the commit the field focus just left made, as `change`, ahead of
/// the `blur` and `focusout` the caller publishes next (HTML: a dirty text
/// control fires `change` before it loses focus).
pub fn flush_field_commit(
    world: &World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
) {
    if let Some(commit) = state.pending_field_commit.take() {
        push_field_commit(world, state, stream, canvas, window, modifiers, commit);
    }
}

/// Publish a text field's commit: `change` of its text, then of its number.
pub fn push_field_commit(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    commit: FieldCommit,
) {
    let Some(sink) = stream else {
        return;
    };
    if let Some(text) = &commit.text {
        crate::systems::push_text_changed(
            world,
            state,
            sink,
            canvas,
            commit.source.clone(),
            window,
            modifiers,
            text,
        );
    }
    if let Some(number) = commit.number {
        push_ui_event(
            world,
            state,
            Some(sink),
            canvas,
            commit.source,
            window,
            UIEventKey::change(UIPropertyId::VALUE),
            modifiers,
            UIActionPayloadData::Value(UIValue::Number(f64::from(number))),
        );
    }
}

/// Publish the blur/focus pair one focus move produces. Each side names the
/// other, so a consumer sees where focus went without correlating two frames.
#[allow(clippy::too_many_arguments)]
pub fn push_focus_change(
    world: &World,
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    previous: Option<UIActionSource>,
    next: Option<UIActionSource>,
) {
    // Each side names the other by the handle the instance already minted for
    // it, so the pair is consistent without asking anything else who that node
    // is.
    let related = |source: Option<&UIActionSource>| source.map_or(0, |source| entity_to_u64(source.node));
    let previous_element = related(previous.as_ref());
    let next_element = related(next.as_ref());
    if stream.is_some() {
        state.note_focus_arrival(next.as_ref().map(|source| source.node));
    }
    if let Some(previous) = previous {
        push_ui_event(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            previous.clone(),
            window,
            UIEventId::Focus.at(UIEventPhase::End),
            modifiers,
            UIActionPayloadData::Focus(next_element),
        );
        push_ui_event(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            previous,
            window,
            UIEventId::FocusOut.at(UIEventPhase::End),
            modifiers,
            UIActionPayloadData::Focus(next_element),
        );
    }
    if let Some(next) = next {
        push_ui_event(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            next.clone(),
            window,
            UIEventId::Focus.at(UIEventPhase::Start),
            modifiers,
            UIActionPayloadData::Focus(previous_element),
        );
        push_ui_event(
            world,
            state,
            stream,
            canvas,
            next,
            window,
            UIEventId::FocusIn.at(UIEventPhase::End),
            modifiers,
            UIActionPayloadData::Focus(previous_element),
        );
    }
}

/// Whether `node` is on screen at all.
///
/// A dialog an author has hidden rather than unmounted is not up, so it neither
/// takes focus nor keeps anything else from taking it. The runtime's own hidden
/// gate resolves to `display: none`, so this one answer covers both.
pub fn shown(view: UITreeView<'_, '_>, node: Entity) -> bool {
    if !view.is_live(node) || view.style(node).visibility != Visibility::Visible {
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
fn depth(view: UITreeView<'_, '_>, node: Entity) -> usize {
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
fn boolean(view: UITreeView<'_, '_>, node: Entity, name: &str) -> Option<bool> {
    Some(view.value(node, name)?.trim() != "false")
}
