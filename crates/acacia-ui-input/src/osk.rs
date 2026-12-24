//! In-engine modal on-screen keyboard for controller text entry.
//!
//! The keyboard is where text comes from while the player drives the UI with
//! a controller and the platform shows no keyboard of its own. It opens for
//! one of the two owners of a window's text input: a UI text field the
//! controller activates, or the game's text sessions, for each session that
//! becomes the newest while the player is on a controller. It spawns a modal
//! overlay canvas with a layout tailored to [`TextInputPurpose`], writes the
//! bottom inset onto [`WindowState::keyboard_inset_bottom`] so CSS
//! `env(keyboard-inset-bottom)` responds, and supports `UI/Navigate`,
//! `UI/Submit` and `UI/Cancel`. Done hands the draft to its owner: a field's
//! value takes it, and the game's sessions read it as committed text and as
//! submitted, after reading it as their composition while it was typed.
//! Cancel hands nothing, and the game's sessions read it as cancelled.
//! Either closes the keyboard and restores focus, as does the game's last
//! session ending.

use std::collections::HashMap;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_events::EngineEventQueue;
use acacia_input::Input;
use acacia_input::engine::InputState;
use acacia_input::ui_bridge::InputDeviceKind;
use acacia_input_core::raw::{TextInputEvent, TextInputPurpose};
use acacia_loader::Handle;
use acacia_text::{TextEditKeys, TextFieldOp};
use acacia_ui_api::{UIActionModifiers, UIFocusDirection};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_mount::action_events::{UIActionSink, UIActionSource};
use acacia_ui_mount::canvas::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, register_canvas_components,
};
use acacia_ui_mount::canvas_state::UIDocumentAssets;
use acacia_ui_mount::ecs_dom::UIWorldViews;
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};
use acacia_ui_mount::systems::canvas_sync::{UICanvasBuildConfig, build_canvas_state_from_doc};
use acacia_ui_mount::systems::controls::{ControlKind, control_kind, field_edit, field_variant};
use acacia_ui_mount::systems::focus::{
    UIFocusModality, flush_field_commit, is_focusable, may_take, order::focus_step, push_focus_change, seat_focus,
};
use acacia_ui_mount::systems::{push_text_changed, push_ui_event};
use acacia_window::{PRIMARY_WINDOW_ID, WindowId, WindowState, Windows};

use super::with_optional_resource;

/// Bottom inset (in layout pixels) reserved when the modal fallback OSK is active.
pub const OSK_KEYBOARD_INSET_HEIGHT: f32 = 220.0;

const SYMBOL_BANK: &[char] = &[
    '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '!', '@', '#', '$', '%', '&', '*', '(', ')', '-', '_', '=', '+',
    '/', '?', ':', ';', ',',
];

#[derive(Clone, Copy, Debug)]
struct SavedFocus {
    canvas: Entity,
    element: Entity,
}

/// The owner of the window's text input the keyboard types for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OskTarget {
    /// A UI text field, whose value the draft replaces on Done.
    Field { canvas: Entity, element: Entity },
    /// The game's text sessions, which read the draft as their composition
    /// and take it as committed text on Done.
    Game,
}

/// Why the keyboard closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Closing {
    /// The player pressed Done: the owner takes the draft, and the game's
    /// sessions read it as committed and submitted.
    Done,
    /// The player cancelled: the owner takes nothing, and the game's sessions
    /// read it as cancelled.
    Cancel,
    /// The game's last text session ended: nothing is handed over.
    SessionsEnded,
}

#[derive(Clone, Debug)]
struct ActiveOskSession {
    canvas: Entity,
    doc_id: AssetId,
    target: OskTarget,
    saved_focus: Option<SavedFocus>,
    previous_windows_inset: Option<f32>,
    previous_primary_inset: Option<f32>,
    purpose: TextInputPurpose,
    draft: String,
    shift: bool,
    symbols: bool,
    alpha_slots: Vec<(Entity, String)>,
}

/// Manages active per-window modal on-screen keyboard sessions.
#[derive(Debug, Default)]
pub struct UIOnScreenKeyboard {
    sessions: HashMap<WindowId, ActiveOskSession>,
    /// The newest game text session the keyboard has opened for, so the
    /// player closing it does not open it again for the same session.
    game_session: Option<u64>,
}

impl Resource for UIOnScreenKeyboard {}

impl UIOnScreenKeyboard {
    pub fn is_open_on(&self, window: WindowId) -> bool {
        self.sessions.contains_key(&window)
    }

    pub fn active_canvas(&self, window: WindowId) -> Option<Entity> {
        self.sessions.get(&window).map(|s| s.canvas)
    }

    pub fn is_canvas_covered(&self, window: WindowId, canvas: Entity) -> bool {
        self.sessions.get(&window).is_some_and(|s| s.canvas != canvas)
    }

    pub fn active_purpose(&self, window: WindowId) -> Option<TextInputPurpose> {
        self.sessions.get(&window).map(|s| s.purpose)
    }

    pub fn active_draft(&self, window: WindowId) -> Option<&str> {
        self.sessions.get(&window).map(|s| s.draft.as_str())
    }

    /// Whether the keyboard open on `window` types for the game's text
    /// sessions rather than for a UI field.
    pub fn types_for_game(&self, window: WindowId) -> bool {
        self.sessions.get(&window).is_some_and(|s| s.target == OskTarget::Game)
    }
}

/// Whether the platform backend reported a native touch on-screen keyboard active on `window`.
pub fn is_native_touch_osk_active(world: &World, window: WindowId) -> bool {
    if world
        .get_resource::<Windows>()
        .is_some_and(|w| w.get(window).is_some_and(|ws| ws.native_touch_osk_active))
    {
        return true;
    }
    world
        .get_resource::<WindowState>()
        .is_some_and(|ws| ws.id == window && ws.native_touch_osk_active)
}

/// Open the modal gamepad OSK on `window` bound to `target_element` in `target_canvas`.
pub fn open_for_field(
    world: &mut World,
    window: WindowId,
    target_canvas: Entity,
    target_element: Entity,
    purpose: TextInputPurpose,
) {
    let target = OskTarget::Field {
        canvas: target_canvas,
        element: target_element,
    };
    open(world, window, target, purpose);
}

/// Keep the keyboard with the game's text sessions, which compose for the
/// primary window: open it there, in the layout for the kind of text the
/// session asks for, when a session becomes the newest while the player
/// drives the UI with a controller, no UI field on the window has focus and
/// the platform shows no keyboard of its own; close it once the last session
/// ends. Returns whether a keyboard opened or closed.
pub(crate) fn follow_game_text_input(world: &mut World) -> bool {
    let Some((newest, purpose, on_controller)) = world.get_resource::<Input>().map(|input| {
        let state = InputState::of(&input);
        (
            state.newest_text_session(),
            state
                .text_input_claim()
                .map_or(TextInputPurpose::Text, |(_, purpose)| purpose),
            state.active_device_kind() == InputDeviceKind::Gamepad,
        )
    }) else {
        return false;
    };
    let window = world
        .get_resource::<Windows>()
        .map_or(PRIMARY_WINDOW_ID, |windows| windows.primary);
    let (open_here, for_game, opened_for) = world
        .get_resource::<UIOnScreenKeyboard>()
        .map_or((false, false, None), |osk| {
            (osk.is_open_on(window), osk.types_for_game(window), osk.game_session)
        });
    if for_game {
        // Open, it types for whichever session is the newest, so one that
        // began meanwhile does not open it again once the player closes it.
        record_game_session(world, newest);
        if newest.is_none() {
            close_session(world, window, Closing::SessionsEnded);
            return true;
        }
        return false;
    }
    if newest.is_none() {
        record_game_session(world, None);
        return false;
    }
    let opens = newest != opened_for
        && !open_here
        && on_controller
        && !field_focused(world, window)
        && !is_native_touch_osk_active(world, window);
    if opens {
        open(world, window, OskTarget::Game, purpose);
        record_game_session(world, newest);
    }
    opens
}

/// Whether an enabled text field on a canvas of `window` has focus, which
/// takes the window's text before the game's sessions. Read from the mounted
/// canvases rather than the frame's routing, which a frame without window
/// input skips.
fn field_focused(world: &World, window: WindowId) -> bool {
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return false;
    };
    let views = UIWorldViews::new(world);
    store.iter().any(|(_, state)| {
        state.target_window == window
            && state.focused_node.is_some_and(|node| {
                let view = views.tree(state);
                control_kind(view, node) == Some(ControlKind::TextInput) && !view.is_disabled(node)
            })
    })
}

fn record_game_session(world: &mut World, session: Option<u64>) {
    if let Some(mut osk) = world.get_resource_mut::<UIOnScreenKeyboard>() {
        osk.game_session = session;
    }
}

fn open(world: &mut World, window: WindowId, target: OskTarget, purpose: TextInputPurpose) {
    if world
        .get_resource::<UIOnScreenKeyboard>()
        .is_some_and(|osk| osk.is_open_on(window))
    {
        return;
    }
    let initial_draft = match target {
        OskTarget::Field { canvas, element } => world
            .get_resource::<UIDocumentStore>()
            .and_then(|store| {
                store
                    .get(canvas)
                    .and_then(|state| state.direct_text_content(world, element))
            })
            .unwrap_or_default(),
        OskTarget::Game => String::new(),
    };

    let doc = crate::osk_layout::document_for_purpose(purpose);
    let doc_id = AssetId::new();
    register_canvas_components(world);
    if !world.resources().contains::<UIDocumentAssets>() {
        world.insert_resource(UIDocumentAssets::default());
    }
    if !world.resources().contains::<UIDocumentStore>() {
        world.insert_resource(UIDocumentStore::new());
    }
    let handle = Handle::new(doc_id);
    let _ = acacia_loader::engine::handle_set_loading(&handle);
    let _ = acacia_loader::engine::handle_set_loaded(&handle, doc.clone());
    world.resource_mut::<UIDocumentAssets>().insert(doc_id, doc.clone());

    if !world.resources().contains::<UIOnScreenKeyboard>() {
        world.insert_resource(UIOnScreenKeyboard::default());
    }

    let ui_canvas = UICanvas::default()
        .with_document_id(handle)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(window)
        .with_sort_layer(u8::MAX)
        .with_sort_order(i16::MAX)
        .with_reference_resolution([960.0, 540.0])
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(100.0)
        .with_world_size([1.0, 1.0])
        .with_depth_test(true)
        .with_face_camera(false);
    let build_cfg = UICanvasBuildConfig {
        target_window: window,
        ..UICanvasBuildConfig::from_canvas(&ui_canvas)
    };
    let osk_canvas = world.spawn();
    world.insert(osk_canvas, ui_canvas);
    let mounted = build_canvas_state_from_doc(world, osk_canvas, &doc, None, build_cfg);
    world.resource_mut::<UIDocumentStore>().insert(osk_canvas, mounted);

    let saved_focus = capture_and_blur_window_focus(world, window, Some(osk_canvas));
    let _ = seat_initial_focus(world, window, osk_canvas);
    let (previous_windows_inset, previous_primary_inset) = apply_window_keyboard_inset(world, window);

    let alpha_slots = collect_alpha_slots(world, osk_canvas);
    world.resource_mut::<UIOnScreenKeyboard>().sessions.insert(
        window,
        ActiveOskSession {
            canvas: osk_canvas,
            doc_id,
            target,
            saved_focus,
            previous_windows_inset,
            previous_primary_inset,
            purpose,
            draft: initial_draft,
            shift: false,
            symbols: false,
            alpha_slots,
        },
    );
    sync_draft_preview(world, window);
}

/// Handle one invoked OSK button action (`acacia-osk-key`) on `window`.
pub fn invoke_key(world: &mut World, window: WindowId, key_attr: &str) {
    enum Outcome {
        Updated,
        ToggleLabels { shift: bool, symbols: bool },
        Done,
        Cancel,
    }

    let outcome = {
        let Some(mut osk) = world.get_resource_mut::<UIOnScreenKeyboard>() else {
            return;
        };
        let Some(session) = osk.sessions.get_mut(&window) else {
            return;
        };
        match key_attr {
            "space" => {
                session.draft.push(' ');
                Outcome::Updated
            }
            "backspace" => {
                session.draft.pop();
                Outcome::Updated
            }
            "shift" => {
                session.shift = !session.shift;
                session.symbols = false;
                Outcome::ToggleLabels {
                    shift: session.shift,
                    symbols: session.symbols,
                }
            }
            "symbols" => {
                session.symbols = !session.symbols;
                Outcome::ToggleLabels {
                    shift: session.shift,
                    symbols: session.symbols,
                }
            }
            "done" => Outcome::Done,
            "cancel" => Outcome::Cancel,
            other => {
                let Some(text) = other.strip_prefix("char:") else {
                    return;
                };
                for ch in text.chars() {
                    if session.shift && !session.symbols && ch.is_ascii_alphabetic() {
                        session.draft.push(ch.to_ascii_uppercase());
                    } else {
                        session.draft.push(ch);
                    }
                }
                Outcome::Updated
            }
        }
    };

    match outcome {
        Outcome::Updated => sync_draft_preview(world, window),
        Outcome::ToggleLabels { shift, symbols } => apply_key_mode_labels(world, window, shift, symbols),
        Outcome::Done => close_session(world, window, Closing::Done),
        Outcome::Cancel => close_session(world, window, Closing::Cancel),
    }
}

/// Cancel an active OSK session on `window` without committing its draft.
pub fn cancel_active(world: &mut World, window: WindowId) -> bool {
    let is_open = world
        .get_resource::<UIOnScreenKeyboard>()
        .is_some_and(|osk| osk.is_open_on(window));
    if is_open {
        close_session(world, window, Closing::Cancel);
    }
    is_open
}

fn close_session(world: &mut World, window: WindowId, closing: Closing) {
    let Some(session) = world
        .get_resource_mut::<UIOnScreenKeyboard>()
        .and_then(|mut osk| osk.sessions.remove(&window))
    else {
        return;
    };

    match session.target {
        OskTarget::Field { canvas, element } => {
            if closing == Closing::Done {
                commit_draft_to_field(world, window, &session.draft, canvas, element);
            }
        }
        OskTarget::Game => tell_game_closed(world, closing, session.draft),
    }

    clear_canvas_focus(world, window, session.canvas);
    restore_window_keyboard_inset(
        world,
        window,
        session.previous_windows_inset,
        session.previous_primary_inset,
    );
    UIDocumentStore::unmount(world, session.canvas);
    if let Some(mut assets) = world.get_resource_mut::<UIDocumentAssets>() {
        assets.remove(session.doc_id);
    }
    let _ = world.despawn(session.canvas);
    if let Some(saved) = session.saved_focus {
        restore_saved_focus(world, window, saved);
    }
}

/// Hand the game's text sessions what the keyboard typed, through the
/// keyboard text both script languages read, the way a platform input method
/// does: they read it in the same frame, and the next poll starts afresh.
fn tell_game(world: &mut World, events: impl IntoIterator<Item = TextInputEvent>) {
    let Some(mut input) = world.get_resource_mut::<Input>() else {
        return;
    };
    let keyboard = &mut InputState::of_mut(&mut input).raw_state.keyboard;
    for event in events {
        keyboard.push_text_event(event);
    }
}

/// Tell the game's text sessions the keyboard closed: Done commits the draft
/// and submits it, Cancel drops it and cancels, and a close because the last
/// session ended only drops it.
fn tell_game_closed(world: &mut World, closing: Closing, draft: String) {
    let Some(mut input) = world.get_resource_mut::<Input>() else {
        return;
    };
    let keyboard = &mut InputState::of_mut(&mut input).raw_state.keyboard;
    if closing == Closing::Done && !draft.is_empty() {
        keyboard.push_text_event(TextInputEvent::Commit(draft));
    }
    keyboard.push_text_event(TextInputEvent::CompositionDisabled);
    match closing {
        Closing::Done => keyboard.submit(),
        Closing::Cancel => keyboard.cancel(),
        Closing::SessionsEnded => {}
    }
}

fn apply_window_keyboard_inset(world: &mut World, window: WindowId) -> (Option<f32>, Option<f32>) {
    let previous_windows = world
        .get_resource_mut::<Windows>()
        .as_deref_mut()
        .and_then(|windows| windows.get_mut(window))
        .map(|ws| {
            let prev = ws.keyboard_inset_bottom;
            let scale = (ws.scale_factor as f32).max(0.0001);
            ws.keyboard_inset_bottom = prev.max(OSK_KEYBOARD_INSET_HEIGHT * scale);
            prev
        });
    let previous_primary = world
        .get_resource_mut::<WindowState>()
        .filter(|ws| ws.id == window)
        .map(|mut ws| {
            let prev = ws.keyboard_inset_bottom;
            let scale = (ws.scale_factor as f32).max(0.0001);
            ws.keyboard_inset_bottom = prev.max(OSK_KEYBOARD_INSET_HEIGHT * scale);
            prev
        });
    (previous_windows, previous_primary)
}

fn restore_window_keyboard_inset(
    world: &mut World,
    window: WindowId,
    previous_windows: Option<f32>,
    previous_primary: Option<f32>,
) {
    if let Some(prev) = previous_windows
        && let Some(mut windows) = world.get_resource_mut::<Windows>()
        && let Some(ws) = windows.get_mut(window)
    {
        ws.keyboard_inset_bottom = prev;
    }
    if let Some(prev) = previous_primary
        && let Some(mut ws) = world.get_resource_mut::<WindowState>()
        && ws.id == window
    {
        ws.keyboard_inset_bottom = prev;
    }
}

fn capture_and_blur_window_focus(
    world: &mut World,
    window: WindowId,
    exclude_canvas: Option<Entity>,
) -> Option<SavedFocus> {
    let target = {
        let store = world.get_resource::<UIDocumentStore>()?;
        store.iter().find_map(|(&entity, state)| {
            if state.target_window == window && Some(entity) != exclude_canvas {
                state.focused_node.map(|node| (entity, node))
            } else {
                None
            }
        })
    }?;
    clear_canvas_focus(world, window, target.0);
    Some(SavedFocus {
        canvas: target.0,
        element: target.1,
    })
}

fn clear_canvas_focus(world: &mut World, window: WindowId, canvas: Entity) {
    with_optional_resource::<EngineEventQueue, _>(world, |world, mut queue| {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            let Some(previous) = seat_focus(world, state, None, UIFocusModality::Programmatic) else {
                return;
            };
            let mut stream = queue.as_deref_mut().map(UIActionSink::new);
            flush_field_commit(world, state, stream.as_mut(), canvas, window, UIActionModifiers::EMPTY);
            push_focus_change(
                world,
                state,
                stream.as_mut(),
                canvas,
                window,
                UIActionModifiers::EMPTY,
                previous.map(|node| UIActionSource::new(world, state, node)),
                None,
            );
            state.mark_dirty_slot(world, state.root(), DirtyFlags::STYLE_DIRTY);
        });
    });
}

fn restore_saved_focus(world: &mut World, window: WindowId, saved: SavedFocus) {
    with_optional_resource::<EngineEventQueue, _>(world, |world, mut queue| {
        UIDocumentStore::with_instance_mut(world, saved.canvas, |world, state| {
            let Ok(node) = state.resolve(world, saved.element) else {
                return;
            };
            let can_focus = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                is_focusable(view, node) && may_take(view, Some(node))
            };
            if !can_focus {
                return;
            }
            let Some(previous) = seat_focus(world, state, Some(node), UIFocusModality::Programmatic) else {
                return;
            };
            let mut stream = queue.as_deref_mut().map(UIActionSink::new);
            flush_field_commit(
                world,
                state,
                stream.as_mut(),
                saved.canvas,
                window,
                UIActionModifiers::EMPTY,
            );
            push_focus_change(
                world,
                state,
                stream.as_mut(),
                saved.canvas,
                window,
                UIActionModifiers::EMPTY,
                previous.map(|prev| UIActionSource::new(world, state, prev)),
                Some(UIActionSource::new(world, state, node)),
            );
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        });
    });
}

fn find_default_focus(world: &World, state: &MountedUIInstance) -> Option<Entity> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    for node in view.pre_order() {
        let autofocus = view
            .value(node, "autofocus")
            .is_some_and(|v| !v.eq_ignore_ascii_case("false"));
        if autofocus && is_focusable(view, node) && may_take(view, Some(node)) {
            return Some(node);
        }
    }
    focus_step(world, state, UIFocusDirection::Next).filter(|&n| is_focusable(view, n) && may_take(view, Some(n)))
}

fn seat_initial_focus(world: &mut World, window: WindowId, canvas: Entity) -> bool {
    with_optional_resource::<EngineEventQueue, _>(world, |world, mut queue| {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            if let Some(current) = state.focused_node {
                let views = UIWorldViews::new(world);
                if is_focusable(views.tree(state), current) {
                    return true;
                }
            }
            let Some(target) = find_default_focus(world, state) else {
                return false;
            };
            let Some(previous) = seat_focus(world, state, Some(target), UIFocusModality::Programmatic) else {
                return false;
            };
            let mut stream = queue.as_deref_mut().map(UIActionSink::new);
            flush_field_commit(world, state, stream.as_mut(), canvas, window, UIActionModifiers::EMPTY);
            push_focus_change(
                world,
                state,
                stream.as_mut(),
                canvas,
                window,
                UIActionModifiers::EMPTY,
                previous.map(|prev| UIActionSource::new(world, state, prev)),
                Some(UIActionSource::new(world, state, target)),
            );
            state.mark_dirty_slot(world, target, DirtyFlags::STYLE_DIRTY);
            true
        })
        .unwrap_or(false)
    })
}

fn commit_draft_to_field(
    world: &mut World,
    window: WindowId,
    draft: &str,
    target_canvas: Entity,
    target_element: Entity,
) {
    with_optional_resource::<EngineEventQueue, _>(world, |world, mut queue| {
        UIDocumentStore::with_instance_mut(world, target_canvas, |world, state| {
            let Ok(control) = state.resolve(world, target_element) else {
                return;
            };

            field_edit::apply_op(world, state, control, TextFieldOp::SelectAll);
            let committed = if draft.is_empty() {
                field_edit::edit(
                    world,
                    state,
                    control,
                    TextFieldOp::Keys(TextEditKeys {
                        backspace: true,
                        ..Default::default()
                    }),
                )
                .unwrap_or_default()
            } else {
                field_edit::edit(world, state, control, TextFieldOp::Commit(draft)).unwrap_or_else(|| draft.to_owned())
            };
            let is_numeric = {
                let views = UIWorldViews::new(world);
                field_variant::is_numeric(views.tree(state), control)
            };
            if is_numeric {
                field_variant::finish_number(world, state, control);
            }

            let final_text = state.direct_text_content(world, control).unwrap_or(committed);
            let mut stream = queue.as_deref_mut().map(UIActionSink::new);
            if let Some(sink) = stream.as_mut() {
                let source = UIActionSource::new(world, state, control);
                acacia_ui_mount::systems::push_text_input(
                    world,
                    state,
                    sink,
                    target_canvas,
                    source.clone(),
                    window,
                    UIActionModifiers::EMPTY,
                    &final_text,
                );
                push_text_changed(
                    world,
                    state,
                    sink,
                    target_canvas,
                    source,
                    window,
                    UIActionModifiers::EMPTY,
                    &final_text,
                );
            }
            field_edit::sync_committed_baseline(world, state, control);
            let action = {
                let views = UIWorldViews::new(world);
                acacia_ui_mount::action_id_for_node(views.tree(state), control)
                    .unwrap_or(acacia_ui_api::UIActionId::NONE)
            };
            push_ui_event(
                world,
                state,
                stream.as_mut(),
                target_canvas,
                UIActionSource::new(world, state, control),
                window,
                acacia_ui_api::UIEventId::Submit.at(acacia_ui_api::UIEventPhase::End),
                UIActionModifiers::EMPTY,
                acacia_ui_api::UIActionPayloadData::Command(acacia_ui_api::UIActionCommand { action, argument: None }),
            );
        });
    });
}

/// Show the draft on the keyboard and, typing for the game, hand it to the
/// game's sessions as their composition.
fn sync_draft_preview(world: &mut World, window: WindowId) {
    let Some((canvas, preview_text, composing)) = world.get_resource::<UIOnScreenKeyboard>().and_then(|osk| {
        osk.sessions.get(&window).map(|session| {
            let shown = if session.purpose == TextInputPurpose::Password {
                "*".repeat(session.draft.chars().count())
            } else if session.draft.is_empty() {
                " ".to_owned()
            } else {
                session.draft.clone()
            };
            let composing = (session.target == OskTarget::Game).then(|| session.draft.clone());
            (session.canvas, shown, composing)
        })
    }) else {
        return;
    };
    if let Some(text) = composing {
        tell_game(world, [TextInputEvent::Preedit { text, selection: None }]);
    }
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        if let Some(draft_idx) = state.query_selector(world, "#osk-draft") {
            let _ = state.write_text_slot(world, draft_idx, &preview_text);
        }
    });
}

fn collect_alpha_slots(world: &World, canvas: Entity) -> Vec<(Entity, String)> {
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return Vec::new();
    };
    let Some(state) = store.get(canvas) else {
        return Vec::new();
    };
    let mut slots = Vec::new();
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    for node_idx in view.pre_order() {
        if let Some(key) = view.value(node_idx, "acacia-osk-key")
            && let Some(suffix) = key.strip_prefix("char:")
            && suffix.len() == 1
            && suffix.chars().all(|c| c.is_ascii_alphabetic())
        {
            slots.push((node_idx, suffix.to_owned()));
        }
    }
    slots
}

fn apply_key_mode_labels(world: &mut World, window: WindowId, shift: bool, symbols: bool) {
    let Some((canvas, alpha_slots)) = world
        .get_resource::<UIOnScreenKeyboard>()
        .and_then(|osk| osk.sessions.get(&window).map(|s| (s.canvas, s.alpha_slots.clone())))
    else {
        return;
    };
    let label = if symbols { "ABC" } else { "123" };
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let symbol_buttons: Vec<Entity> = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            view.pre_order()
                .filter(|&node| view.tag(node) == "button" && view.value(node, "acacia-osk-key") == Some("symbols"))
                .collect()
        };
        for button in symbol_buttons {
            let _ = state.write_text_slot(world, button, label);
        }
        for (slot_pos, &(node_idx, ref base)) in alpha_slots.iter().enumerate() {
            let next_ch = if symbols {
                SYMBOL_BANK[slot_pos % SYMBOL_BANK.len()].to_string()
            } else if shift {
                base.to_ascii_uppercase()
            } else {
                base.to_ascii_lowercase()
            };
            let next_key = format!("char:{next_ch}");
            state.set_value_slot(world, node_idx, "acacia-osk-key", &next_key);
            let _ = state.write_text_slot(world, node_idx, &next_ch);
        }
    });
}
