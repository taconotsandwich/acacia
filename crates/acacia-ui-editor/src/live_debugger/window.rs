//! Managed editor window displaying live Play UI trees, geometry, flags, and
//! computed CSS styles via `InspectionTransport`.

use std::time::{Duration, Instant};

use acacia_editor_rs::{
    EditorContext, EditorGui, EditorWindow, EditorWindows, WindowHandle, editor_window,
    ui::{
        UiActionPayloadData, UiCollectionKeyKind, UiEventId, UiEventPhase, UiPropertyId, UiValueData,
        presentation::{UiActionEvent, UiBindingWrite, UiCollectionField, UiCollectionKey, UiCollectionRecord},
    },
};

use super::model::UiLiveDebuggerModel;

acacia_editor_rs::package_asset!("ui-live-debugger.html");

const DOCUMENT: &str = "package://acacia-ui/ui-live-debugger.html";
const POLL_INTERVAL: Duration = Duration::from_millis(120);

/// Live UI debugger dock window (`Window -> UI Live Debugger`).
pub struct UiLiveDebuggerWindow {
    gui: Option<EditorGui<Self>>,
    model: UiLiveDebuggerModel,
    last_poll: Option<Instant>,
    force_refresh: bool,
    last_rendered: String,
}

impl Default for UiLiveDebuggerWindow {
    fn default() -> Self {
        Self {
            gui: None,
            model: UiLiveDebuggerModel::default(),
            last_poll: None,
            force_refresh: true,
            last_rendered: String::new(),
        }
    }
}

#[editor_window(id = "acacia.ui.live_debugger", title = "UI Live Debugger", dock = "Right")]
impl EditorWindow for UiLiveDebuggerWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;

        gui.on_action("ui-debug-refresh", |window, _, action| {
            if is_click(&action) {
                window.force_refresh = true;
                window.refresh_and_paint()?;
            }
            Ok(())
        })?;
        gui.on_action("ui-debug-canvas", |window, _, action| {
            if is_click(&action) {
                window.model.cycle_canvas();
                window.force_refresh = true;
                window.paint()?;
            }
            Ok(())
        })?;
        gui.on_action("ui-debug-hidden", |window, _, action| {
            if is_click(&action) {
                window.model.toggle_include_hidden();
                window.force_refresh = true;
                window.refresh_and_paint()?;
            }
            Ok(())
        })?;
        gui.on_action("ui-debug-initial", |window, _, action| {
            if is_click(&action) {
                window.model.toggle_show_initial_styles();
                window.force_refresh = true;
                window.refresh_and_paint()?;
            }
            Ok(())
        })?;
        gui.on_action("ui-debug-filter", |window, _, action| {
            if let Some(text) = read_action_text(&action)? {
                window.model.set_style_filter(&text);
                window.force_refresh = true;
                window.refresh_and_paint()?;
            }
            Ok(())
        })?;
        gui.on_action("ui-debug-element-row", |window, _, action| {
            if is_click(&action)
                && let Some(key) = action.event.collection_key.get()
                && key.kind == UiCollectionKeyKind::Integer
                && let Ok(node) = u32::try_from(key.integer)
            {
                window.model.select_node(Some(node));
                window.force_refresh = true;
                window.refresh_and_paint()?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let now = Instant::now();
        let due = self.force_refresh
            || self
                .last_poll
                .is_none_or(|prev| now.duration_since(prev) >= POLL_INTERVAL);
        if !due {
            return Ok(());
        }
        self.refresh_and_paint()
    }
}

impl UiLiveDebuggerWindow {
    fn refresh_and_paint(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let context = EditorContext::current()?;
        self.model.refresh(&|api, arguments| context.invoke(api, arguments))?;
        self.last_poll = Some(Instant::now());
        self.force_refresh = false;
        self.paint()
    }

    fn paint(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(gui) = &self.gui else {
            return Ok(());
        };
        let Some(presentation) = gui.presentation()? else {
            return Ok(());
        };
        let selected = self.model.selected_view();
        let signature = format!(
            "{}|{}|{}|{:?}|{:?}",
            self.model.status(),
            self.model.canvas_info(),
            selected.title,
            self.model.tree_rows(),
            self.model.style_rows()
        );
        if signature == self.last_rendered {
            return Ok(());
        }

        presentation.apply_bindings(&[
            UiBindingWrite::new("ui_debug_status", self.model.status()),
            UiBindingWrite::new("ui_debug_canvas_label", self.model.canvas_label()),
            UiBindingWrite::new("ui_debug_canvas_info", self.model.canvas_info()),
            UiBindingWrite::new("ui_debug_include_hidden", self.model.include_hidden()),
            UiBindingWrite::new("ui_debug_show_initial", self.model.show_initial_styles()),
            UiBindingWrite::new("ui_debug_style_filter", self.model.style_filter()),
            UiBindingWrite::new("ui_debug_selected_title", selected.title.as_str()),
            UiBindingWrite::new("ui_debug_layout_rect", selected.layout_rect.as_str()),
            UiBindingWrite::new("ui_debug_content_rect", selected.content_rect.as_str()),
            UiBindingWrite::new("ui_debug_clip_rect", selected.clip_rect.as_str()),
            UiBindingWrite::new("ui_debug_flags", selected.flags.as_str()),
            UiBindingWrite::new("ui_debug_text_preview", selected.text_preview.as_str()),
        ])?;

        let element_records: Vec<UiCollectionRecord> = self
            .model
            .tree_rows()
            .iter()
            .map(|row| {
                let state = match (row.selected, row.hidden) {
                    (true, true) => "selected hidden-node",
                    (true, false) => "selected",
                    (false, true) => "hidden-node",
                    (false, false) => "",
                };
                UiCollectionRecord::new(
                    UiCollectionKey::Integer(i64::from(row.node_index)),
                    vec![
                        UiCollectionField::new("label", row.label.as_str()),
                        UiCollectionField::new("flags", row.flags.as_str()),
                        UiCollectionField::new("state", state),
                    ],
                )
            })
            .collect();
        presentation.replace_collection("ui-debug-elements", &element_records)?;

        let style_records: Vec<UiCollectionRecord> = self
            .model
            .style_rows()
            .iter()
            .map(|row| {
                let kind = if row.non_initial { "non-initial" } else { "initial" };
                UiCollectionRecord::new(
                    UiCollectionKey::Text(row.property.clone()),
                    vec![
                        UiCollectionField::new("property", row.property.as_str()),
                        UiCollectionField::new("value", row.value.as_str()),
                        UiCollectionField::new("kind", kind),
                    ],
                )
            })
            .collect();
        presentation.replace_collection("ui-debug-styles", &style_records)?;

        gui.request_repaint()?;
        self.last_rendered = signature;
        Ok(())
    }
}

fn is_click(action: &UiActionEvent<'_>) -> bool {
    action.event.what() == (UiEventId::Click, UiEventPhase::End)
}

fn read_action_text(action: &UiActionEvent<'_>) -> Result<Option<String>, String> {
    if action.event.what() != (UiEventId::Input, UiEventPhase::End)
        || action.event.subject != UiPropertyId::TEXT.value()
    {
        return Ok(None);
    }
    let Ok(UiActionPayloadData::Value(value)) = action.event.payload.data() else {
        return Ok(None);
    };
    let Ok(UiValueData::Text(text)) = value.data() else {
        return Ok(None);
    };
    action
        .message
        .string(text)
        .map(|s| Some(s.to_string()))
        .map_err(|err| err.to_string())
}

#[acacia_script_rs::editor::menu_item("Window/UI Live Debugger")]
fn open_ui_live_debugger() {
    if let Err(error) = EditorWindows::open::<UiLiveDebuggerWindow>() {
        eprintln!("Failed to open UI Live Debugger: {error}");
    }
}

#[cfg(test)]
#[path = "../tests/live_debugger/window.rs"]
mod tests;
