//! In-engine modal on-screen keyboard fallback for gamepad/controller text entry.
//!
//! When a non-keyboard controller activates an editable text control and no
//! platform native touch OSK is active, this spawns a modal overlay canvas with
//! layout/character sets tailored to [`UITextInputPurpose`], writes the bottom
//! inset onto [`WindowState::keyboard_inset_bottom`] so CSS
//! `env(keyboard-inset-bottom)` responds, supports `UI/Navigate`, `UI/Submit`,
//! and `UI/Cancel`, and commits edited text back into the claimed input field
//! while restoring focus on close.

use std::collections::HashMap;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_events::EngineEventQueue;
use acacia_loader::Handle;
use acacia_ui_api::input_port::{UIInputPort, UITextInputPurpose};
use acacia_ui_api::{UIActionModifiers, UIElementId, UIFocusDirection};
use acacia_ui_core::CompiledUIDocument;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_mount::action_events::{UIActionSink, UIActionSource};
use acacia_ui_mount::canvas::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, register_canvas_components,
};
use acacia_ui_mount::canvas_state::UIDocumentAssets;
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};
use acacia_ui_mount::systems::canvas_sync::{UICanvasBuildConfig, build_canvas_state_from_doc};
use acacia_ui_mount::systems::controls::{field_edit, field_variant};
use acacia_ui_mount::systems::focus::{
    UIFocusModality, flush_field_commit, is_focusable, may_take, order::focus_step, push_focus_change, seat_focus,
};
use acacia_ui_mount::systems::{push_text_changed, push_ui_event};
use acacia_ui_text::{TextEditKeys, TextFieldOp};
use acacia_window::{WindowId, WindowState, Windows};

/// Bottom inset (in layout pixels) reserved when the modal fallback OSK is active.
pub const OSK_KEYBOARD_INSET_HEIGHT: f32 = 220.0;

const OSK_TEXT_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/osk_text.uic"));
const OSK_EMAIL_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/osk_email.uic"));
const OSK_URL_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/osk_url.uic"));
const OSK_NUMBER_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/osk_number.uic"));
const OSK_DECIMAL_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/osk_decimal.uic"));
const OSK_PHONE_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/osk_phone.uic"));

const SYMBOL_BANK: &[char] = &[
    '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '!', '@', '#', '$', '%', '&', '*', '(', ')', '-', '_', '=', '+',
    '/', '?', ':', ';', ',',
];

#[derive(Clone, Copy, Debug)]
struct SavedFocus {
    canvas: Entity,
    element: UIElementId,
}

#[derive(Clone, Debug)]
struct ActiveOskSession {
    canvas: Entity,
    doc_id: AssetId,
    target_canvas: Entity,
    target_element: UIElementId,
    saved_focus: Option<SavedFocus>,
    previous_windows_inset: Option<f32>,
    previous_primary_inset: Option<f32>,
    purpose: UITextInputPurpose,
    draft: String,
    shift: bool,
    symbols: bool,
    alpha_slots: Vec<(u32, String)>,
}

/// Manages active per-window modal on-screen keyboard sessions.
#[derive(Debug, Default)]
pub struct UIOnScreenKeyboard {
    sessions: HashMap<WindowId, ActiveOskSession>,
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

    pub fn active_purpose(&self, window: WindowId) -> Option<UITextInputPurpose> {
        self.sessions.get(&window).map(|s| s.purpose)
    }

    pub fn active_draft(&self, window: WindowId) -> Option<&str> {
        self.sessions.get(&window).map(|s| s.draft.as_str())
    }
}

/// Whether the platform backend reported a native touch on-screen keyboard active on `window`.
pub fn is_native_touch_osk_active(world: &World, window: WindowId, port: &UIInputPort) -> bool {
    if port.native_touch_osk_active() {
        return true;
    }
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
    target_element: UIElementId,
    target_node: u32,
    purpose: UITextInputPurpose,
) {
    if world
        .get_resource::<UIOnScreenKeyboard>()
        .is_some_and(|osk| osk.is_open_on(window))
    {
        return;
    }
    let initial_draft = world
        .get_resource::<UIDocumentStore>()
        .and_then(|store| {
            store
                .get(target_canvas)
                .and_then(|state| state.direct_text_content(target_node))
        })
        .unwrap_or_default();

    let bytes = template_bytes_for_purpose(purpose);
    let doc = CompiledUIDocument::from_bytes(bytes).expect("embedded OSK document decodes cleanly");
    let doc_id = AssetId::new();
    register_canvas_components(world);
    if !world.resources().contains::<UIDocumentAssets>() {
        world.insert_resource(UIDocumentAssets::default());
    }
    if !world.resources().contains::<UIDocumentStore>() {
        world.insert_resource(UIDocumentStore::new());
    }
    let handle = Handle::new(doc_id);
    let _ = handle.set_loading();
    let _ = handle.set_loaded(doc.clone());
    world.resource_mut::<UIDocumentAssets>().insert(doc_id, doc.clone());

    if !world.resources().contains::<UIOnScreenKeyboard>() {
        world.insert_resource(UIOnScreenKeyboard::default());
    }

    let ui_canvas = UICanvas {
        document_id: handle,
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: window,
        sort_layer: u8::MAX,
        sort_order: i16::MAX,
        target_camera: None,
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: true,
        face_camera: false,
        clock: None,
    };
    let build_cfg = UICanvasBuildConfig {
        target_window: window,
        ..UICanvasBuildConfig::from_canvas(&ui_canvas)
    };
    let osk_canvas = world.spawn();
    world.insert(osk_canvas, ui_canvas);
    let mounted = build_canvas_state_from_doc(&doc, None, build_cfg);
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
            target_canvas,
            target_element,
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
        let Some(osk) = world.get_resource_mut::<UIOnScreenKeyboard>() else {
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
        Outcome::Done => close_session(world, window, true),
        Outcome::Cancel => close_session(world, window, false),
    }
}

/// Cancel an active OSK session on `window` without committing its draft.
pub fn cancel_active(world: &mut World, window: WindowId) -> bool {
    let is_open = world
        .get_resource::<UIOnScreenKeyboard>()
        .is_some_and(|osk| osk.is_open_on(window));
    if is_open {
        close_session(world, window, false);
    }
    is_open
}

fn close_session(world: &mut World, window: WindowId, commit: bool) {
    let Some(session) = world
        .get_resource_mut::<UIOnScreenKeyboard>()
        .and_then(|osk| osk.sessions.remove(&window))
    else {
        return;
    };

    if commit {
        commit_draft_to_target(world, window, &session);
    }

    clear_canvas_focus(world, window, session.canvas);
    restore_window_keyboard_inset(
        world,
        window,
        session.previous_windows_inset,
        session.previous_primary_inset,
    );
    if let Some(store) = world.get_resource_mut::<UIDocumentStore>() {
        store.remove(session.canvas);
    }
    if let Some(assets) = world.get_resource_mut::<UIDocumentAssets>() {
        assets.remove(session.doc_id);
    }
    let _ = world.despawn(session.canvas);
    if let Some(saved) = session.saved_focus {
        restore_saved_focus(world, window, saved);
    }
}

fn apply_window_keyboard_inset(world: &mut World, window: WindowId) -> (Option<f32>, Option<f32>) {
    let previous_windows = world
        .get_resource_mut::<Windows>()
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
        .map(|ws| {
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
        && let Some(windows) = world.get_resource_mut::<Windows>()
        && let Some(ws) = windows.get_mut(window)
    {
        ws.keyboard_inset_bottom = prev;
    }
    if let Some(prev) = previous_primary
        && let Some(ws) = world.get_resource_mut::<WindowState>()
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
                state.focused_node.map(|node| (entity, state.identify(node)))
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
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let Some(state) = store.get_mut(canvas) else {
        return;
    };
    let Some(previous) = seat_focus(state, None, UIFocusModality::Programmatic) else {
        return;
    };
    let mut stream_queue = resources.borrow_mut::<EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    flush_field_commit(state, stream.as_mut(), canvas, window, UIActionModifiers::EMPTY);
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

fn restore_saved_focus(world: &mut World, window: WindowId, saved: SavedFocus) {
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
    let Some(previous) = seat_focus(state, Some(node), UIFocusModality::Programmatic) else {
        return;
    };
    let mut stream_queue = resources.borrow_mut::<EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    flush_field_commit(state, stream.as_mut(), saved.canvas, window, UIActionModifiers::EMPTY);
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
        let autofocus = view
            .value(node, "autofocus")
            .is_some_and(|v| !v.eq_ignore_ascii_case("false"));
        if autofocus && is_focusable(view, node) && may_take(view, Some(node)) {
            return Some(node);
        }
    }
    focus_step(state, UIFocusDirection::Next).filter(|&n| is_focusable(view, n) && may_take(view, Some(n)))
}

fn seat_initial_focus(world: &mut World, window: WindowId, canvas: Entity) -> bool {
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
    let Some(previous) = seat_focus(state, Some(target), UIFocusModality::Programmatic) else {
        return false;
    };
    let mut stream_queue = resources.borrow_mut::<EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    flush_field_commit(state, stream.as_mut(), canvas, window, UIActionModifiers::EMPTY);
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

fn commit_draft_to_target(world: &mut World, window: WindowId, session: &ActiveOskSession) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let Some(state) = store.get_mut(session.target_canvas) else {
        return;
    };
    let Ok(control) = state.resolve(session.target_element) else {
        return;
    };

    field_edit::apply_op(state, control, TextFieldOp::SelectAll);
    let committed = if session.draft.is_empty() {
        field_edit::edit(
            state,
            control,
            TextFieldOp::Keys(TextEditKeys {
                backspace: true,
                ..Default::default()
            }),
        )
        .unwrap_or_default()
    } else {
        field_edit::edit(state, control, TextFieldOp::Commit(&session.draft)).unwrap_or_else(|| session.draft.clone())
    };
    if field_variant::is_numeric(state.view(), control) {
        field_variant::finish_number(state, control);
    }

    let final_text = state.direct_text_content(control).unwrap_or(committed);
    let mut stream_queue = resources.borrow_mut::<EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(UIActionSink::new);
    if let Some(sink) = stream.as_mut() {
        let source = UIActionSource::new(state, control);
        acacia_ui_mount::systems::push_text_input(
            state,
            sink,
            session.target_canvas,
            source.clone(),
            window,
            UIActionModifiers::EMPTY,
            &final_text,
        );
        push_text_changed(
            state,
            sink,
            session.target_canvas,
            source,
            window,
            UIActionModifiers::EMPTY,
            &final_text,
        );
    }
    field_edit::sync_committed_baseline(state, control);
    push_ui_event(
        state,
        stream.as_mut(),
        session.target_canvas,
        UIActionSource::new(state, control),
        window,
        acacia_ui_api::UIEventId::Submit.at(acacia_ui_api::UIEventPhase::End),
        UIActionModifiers::EMPTY,
        acacia_ui_api::UIActionPayloadData::Command(acacia_ui_api::UIActionCommand {
            action: acacia_ui_mount::action_id_for_node(state.dom(), control)
                .unwrap_or(acacia_ui_api::UIActionId::NONE),
            argument: acacia_ui_api::UIOptionValue::none(),
        }),
    );
}

fn sync_draft_preview(world: &mut World, window: WindowId) {
    let Some((canvas, preview_text)) = world.get_resource::<UIOnScreenKeyboard>().and_then(|osk| {
        osk.sessions.get(&window).map(|session| {
            let shown = if session.purpose == UITextInputPurpose::Password {
                "*".repeat(session.draft.chars().count())
            } else if session.draft.is_empty() {
                " ".to_owned()
            } else {
                session.draft.clone()
            };
            (session.canvas, shown)
        })
    }) else {
        return;
    };
    let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
        return;
    };
    let Some(state) = store.get_mut(canvas) else {
        return;
    };
    let Some(draft_idx) = state.dom().query_selector("#osk-draft") else {
        return;
    };
    if let Some(mut node) = state.live_node_mut(draft_idx) {
        let _ = node.write_text(&preview_text);
    }
}

fn collect_alpha_slots(world: &World, canvas: Entity) -> Vec<(u32, String)> {
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return Vec::new();
    };
    let Some(state) = store.get(canvas) else {
        return Vec::new();
    };
    let mut slots = Vec::new();
    let view = state.view();
    for live in view.live_nodes() {
        let node_idx = live.index();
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
    let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
        return;
    };
    let Some(state) = store.get_mut(canvas) else {
        return;
    };

    let label = if symbols { "ABC" } else { "123" };
    state.for_each_live_node_mut(|mut node| {
        if node.node().tag == "button" && node.view().value(node.index(), "acacia-osk-key") == Some("symbols") {
            let _ = node.write_text(label);
        }
    });
    for (slot_pos, (node_idx, base)) in alpha_slots.iter().enumerate() {
        let next_ch = if symbols {
            SYMBOL_BANK[slot_pos % SYMBOL_BANK.len()].to_string()
        } else if shift {
            base.to_ascii_uppercase()
        } else {
            base.to_ascii_lowercase()
        };
        let next_key = format!("char:{next_ch}");
        if let Some(mut node) = state.live_node_mut(*node_idx) {
            node.set_value("acacia-osk-key", &next_key);
            let _ = node.write_text(&next_ch);
        }
    }
}

fn template_bytes_for_purpose(purpose: UITextInputPurpose) -> &'static [u8] {
    match purpose {
        UITextInputPurpose::Number => OSK_NUMBER_BYTES,
        UITextInputPurpose::Decimal => OSK_DECIMAL_BYTES,
        UITextInputPurpose::Phone => OSK_PHONE_BYTES,
        UITextInputPurpose::Email => OSK_EMAIL_BYTES,
        UITextInputPurpose::Url => OSK_URL_BYTES,
        UITextInputPurpose::Text | UITextInputPurpose::Password | UITextInputPurpose::Search => OSK_TEXT_BYTES,
    }
}
