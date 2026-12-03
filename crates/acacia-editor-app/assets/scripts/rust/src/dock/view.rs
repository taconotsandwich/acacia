use acacia_ui_script::{UiCollectionRow, UiCollectionRows};
use std::collections::BTreeMap;

use acacia_editor::dock::controller::{DockTab, DockWindow};
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase};
use acacia_ui_controls::pointer::{Effect, Event, Phase, PointerGesture, Policy};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};

use super::{DockAction, DockFrame, DockRequest, EditorDock};
use crate::{collection_elements::SetStyle, elements::Elements};

#[derive(Clone, Default)]
pub struct DockView {
    document: Option<(UiDocumentInstanceId, u32)>,
    frame: Option<DockFrame>,
    focused_panel: Option<String>,
    playing: bool,
    items: crate::collection_elements::CollectionElements,
    gesture: PointerGesture,
    capture: Option<(UiElementId, u64)>,
    splitter: Option<bool>,
    pointer_terminal: bool,
    /// Whether the tabs were last published mid-drag, when their hints hide.
    dragging: bool,
}

impl DockView {
    pub fn focused_panel<'a>(&self, snapshot: &UiPresentationSnapshot, frame: &'a DockFrame) -> Option<&'a str> {
        let contains_focus = |key: &str| {
            self.items
                .get(key)
                .and_then(|element| snapshot.element(element))
                .is_some_and(|element| element.visible.get() && element.focus_within.get())
        };
        frame
            .leaves
            .iter()
            .find(|leaf| {
                !leaf.empty
                    && (contains_focus(&format!("extension:{}", leaf.selected_panel))
                        || leaf
                            .tabs
                            .iter()
                            .any(|tab| contains_focus(&format!("tab:{}", tab.panel_id))))
            })
            .map(|leaf| leaf.selected_panel.as_str())
    }

    pub fn begin_frame(&mut self) {
        self.pointer_terminal = false;
    }

    pub fn cancel(&mut self, dock: &mut EditorDock) -> bool {
        let Some((_, window)) = self.capture.take() else {
            return false;
        };
        let action = if self.splitter.take().is_some() {
            DockAction::FinishSplitterDrag
        } else {
            DockAction::CancelPanelDrag
        };
        self.gesture = PointerGesture::default();
        dock.requests.push(DockRequest { window, action });
        true
    }

    pub fn lost_capture(&self, snapshot: &UiPresentationSnapshot, frames: &acacia_window::WindowInputFrames) -> bool {
        let Some((element, window)) = self.capture else {
            return false;
        };
        snapshot
            .element(element)
            .is_none_or(|element| !element.visible.get())
            // The drag outlives its window's focus, as Slint's press does: the
            // platform still reports the release to this window.
            || frames
                .get(acacia_window::WindowId(window))
                .is_none_or(|frame| {
                    frame
                        .key_transitions()
                        .iter()
                        .any(|key| key.pressed && key.control_path == "Keyboard/Escape")
                })
    }

    pub fn matches(&self, frame: Option<&DockFrame>, focused_panel: Option<&str>, playing: bool) -> bool {
        self.frame.as_ref() == frame
            && self.focused_panel.as_deref() == focused_panel
            && self.playing == playing
            && self.dragging == self.panel_drag()
    }

    fn panel_drag(&self) -> bool {
        self.splitter.is_none() && self.gesture.phase == Phase::Dragging
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    pub fn handle(&mut self, event: &UiActionEvent, dock: &mut EditorDock) -> bool {
        if self.capture.is_some_and(|(source, _)| source == event.source())
            && matches!(
                event.what(),
                (UiEventId::Press, UiEventPhase::Cancel) | (UiEventId::Mount, UiEventPhase::End)
            )
        {
            return self.cancel(dock);
        }
        let action = match (event.authored_id(), event.payload()) {
            ("dock-tab", Some(UiActionPayloadData::Pointer(pointer))) => {
                let transition = match event.what() {
                    (UiEventId::Press, UiEventPhase::Start)
                        if pointer.button == acacia_ui_api::UiPointerButton::Primary =>
                    {
                        Event::Press
                    }
                    (UiEventId::Hover, UiEventPhase::Update) => Event::Move,
                    (UiEventId::Press, UiEventPhase::End)
                        if pointer.button == acacia_ui_api::UiPointerButton::Primary =>
                    {
                        Event::Release
                    }
                    (UiEventId::Press, UiEventPhase::Cancel) => Event::Cancel,
                    _ => return false,
                };
                let Some(panel) = event.item_text_key() else {
                    return false;
                };
                let position = [pointer.window_x, pointer.window_y];
                self.pointer_terminal = transition == Event::Release;
                if transition == Event::Press {
                    self.cancel(dock);
                    self.capture = Some((event.source(), event.window()));
                } else if self.capture != Some((event.source(), event.window())) {
                    return true;
                }
                if transition == Event::Release {
                    self.capture = None;
                }
                match self.gesture.transition(transition, panel, position, true, Policy::DOCK) {
                    Effect::Start => Some(DockAction::BeginPanelDrag {
                        panel: panel.to_owned(),
                        position,
                    }),
                    Effect::Move => Some(DockAction::MovePanelDrag(position)),
                    Effect::Drop => Some(DockAction::FinishPanelDrag(position)),
                    Effect::Cancel => Some(DockAction::CancelPanelDrag),
                    Effect::Click => Some(DockAction::Select(panel.to_owned())),
                    Effect::None => None,
                }
            }
            ("dock-tab", Some(UiActionPayloadData::Command(_))) => {
                if std::mem::take(&mut self.pointer_terminal) {
                    return true;
                }
                event.item_text_key().map(|panel| DockAction::Select(panel.to_owned()))
            }
            ("dock-float", Some(UiActionPayloadData::Command(_))) => {
                event.item_text_key().map(|panel| DockAction::Float(panel.to_owned()))
            }
            ("dock-close", Some(UiActionPayloadData::Command(_))) => {
                event.item_text_key().map(|panel| DockAction::Toggle(panel.to_owned()))
            }
            ("dock-reset" | "top-layout-reset", Some(UiActionPayloadData::Command(_))) => Some(DockAction::Reset),
            ("dock-redock", Some(UiActionPayloadData::Command(_))) => {
                self.frame.as_ref().and_then(|frame| match &frame.owner {
                    DockWindow::Floating(panel) => Some(DockAction::Redock(panel.clone())),
                    _ => None,
                })
            }
            ("dock-splitter", Some(UiActionPayloadData::Pointer(pointer))) => {
                let index = event.item_text_key().and_then(|key| key.parse::<usize>().ok());
                let Some(vertical) = index
                    .and_then(|index| self.frame.as_ref()?.splitters.get(index))
                    .map(|splitter| splitter.vertical)
                else {
                    return false;
                };
                let origin = dock.bounds.get(&event.window()).copied().unwrap_or_default();
                let cursor = if vertical {
                    pointer.window_x - origin[0]
                } else {
                    pointer.window_y - origin[1]
                };
                match event.what() {
                    (UiEventId::Press, UiEventPhase::Start)
                        if pointer.button == acacia_ui_api::UiPointerButton::Primary =>
                    {
                        self.cancel(dock);
                        self.capture = Some((event.source(), event.window()));
                        self.splitter = Some(vertical);
                        Some(DockAction::BeginSplitterDrag {
                            index: index.unwrap(),
                            cursor,
                        })
                    }
                    (UiEventId::Hover, UiEventPhase::Update)
                        if self.splitter.is_some() && self.capture == Some((event.source(), event.window())) =>
                    {
                        Some(DockAction::MoveSplitterDrag(cursor))
                    }
                    (UiEventId::Press, UiEventPhase::End)
                        if pointer.button == acacia_ui_api::UiPointerButton::Primary
                            && self.capture == Some((event.source(), event.window()))
                            && self.splitter.take().is_some() =>
                    {
                        self.capture = None;
                        Some(DockAction::FinishSplitterDrag)
                    }
                    _ => None,
                }
            }
            _ => return false,
        };
        if let Some(action) = action {
            dock.requests.push(DockRequest {
                window: event.window(),
                action,
            });
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        frame: &DockFrame,
        focused_panel: Option<&str>,
        playing: bool,
        windows: &[acacia_editor_host::managed_editor::presentation::RegisteredWindowView],
        elements: &Elements,
        collections: &mut UiCollectionRows,
    ) {
        let remounted = self.document != Some((document, generation));
        if remounted {
            self.items.clear(commands);
            self.gesture = PointerGesture::default();
            self.document = Some((document, generation));
        }
        let floating = matches!(frame.owner, DockWindow::Floating(_));
        crate::presentation::flag(commands, document, "main-window", !floating);
        crate::presentation::flag(commands, document, "floating-window", floating);
        crate::presentation::text(commands, document, "dock-redock-tooltip", &redock_tooltip(frame));
        // The tabs hide their hints while a panel is dragged. The rows stay as
        // they are, so the tab holding the drag keeps its pointer: the strip
        // alone says whether the pointer is in this window, where the tab
        // holding the drag keeps its hover fill, as Slint's grabbed touch
        // area does.
        self.dragging = self.panel_drag();
        crate::presentation::text(
            commands,
            document,
            "dock-tabs-class",
            match (self.dragging, frame.avatar.is_some()) {
                (true, true) => "dragging-in",
                (true, false) => "dragging",
                (false, _) => "",
            },
        );
        let mut positions = BTreeMap::new();
        let leaves = frame
            .leaves
            .iter()
            .enumerate()
            .map(|(index, leaf)| {
                positions.insert(format!("leaf:{index}"), [leaf.x, leaf.y, leaf.w, leaf.h]);
                UiCollectionRow::new(index.to_string())
                    .text("class", if floating { "floating" } else { "" })
                    .flag("empty", leaf.empty)
            })
            .collect();
        let changed = collections.publish(commands, document, "dock-leaves", leaves);
        if let Some(view) = elements.get("dock-leaves") {
            for index in 0..frame.leaves.len() {
                let key = format!("leaf:{index}");
                self.items
                    .request(commands, view, key, &index.to_string(), "dock-leaf", changed);
            }
        }
        let active_focus = focused_panel.or_else(|| {
            frame
                .leaves
                .iter()
                .find(|leaf| leaf.selected_panel == "viewport")
                .map(|leaf| leaf.selected_panel.as_str())
        });
        let accent_class = if playing { "playing" } else { "edit" };
        let mut tabs = Vec::new();
        for leaf in &frame.leaves {
            if floating {
                for (index, tab) in leaf.tabs.iter().enumerate() {
                    tabs.push(
                        UiCollectionRow::new(&tab.panel_id)
                            .text("title", &tab.title)
                            .text("tooltip", tab_tooltip(&frame.owner, tab))
                            .text("class", "floating")
                            .text("size", "")
                            .text("tab-accent", accent_class)
                            .flag("focused", tab.active),
                    );
                    positions.insert(
                        format!("tab:{}", tab.panel_id),
                        [
                            leaf.x + index as f32 * FLOATING_TAB_WIDTH,
                            leaf.y,
                            FLOATING_TAB_WIDTH,
                            acacia_editor_theme::TAB_HEIGHT,
                        ],
                    );
                }
                continue;
            }
            const TAB_STRIP_INSET: f32 = 4.0;
            const TAB_GAP: f32 = 2.0;
            const TAB_TOP_GAP: f32 = 3.0;
            let count = leaf.tabs.len().max(1);
            let compact = (leaf.w / count as f32) < 88.0;
            let char_w = if compact { 6.2 } else { 6.8 };
            let ideals: Vec<f32> = leaf
                .tabs
                .iter()
                .map(|tab| {
                    let label = if compact { &tab.short_title } else { &tab.title };
                    (label.chars().count() as f32 * char_w + 22.0).clamp(56.0, 160.0)
                })
                .collect();
            let available = (leaf.w - TAB_STRIP_INSET * 2.0).max(0.0);
            let gaps = TAB_GAP * leaf.tabs.len().saturating_sub(1) as f32;
            let sum: f32 = ideals.iter().sum();
            let scale = if available > gaps && sum > available - gaps && sum > 0.0 {
                (available - gaps) / sum
            } else {
                1.0
            };
            let mut cursor_x = leaf.x + TAB_STRIP_INSET;
            let leaf_focused = active_focus == Some(leaf.selected_panel.as_str());
            for (tab, ideal) in leaf.tabs.iter().zip(ideals) {
                let width = if scale < 1.0 { (ideal * scale).max(24.0) } else { ideal };
                let class = if tab.active { "active" } else { "" };
                tabs.push(
                    UiCollectionRow::new(&tab.panel_id)
                        .text("title", if compact { &tab.short_title } else { &tab.title })
                        .text("tooltip", tab_tooltip(&frame.owner, tab))
                        .text("class", class)
                        .text("size", if compact { "compact" } else { "" })
                        .text("tab-accent", accent_class)
                        .flag("focused", tab.active && leaf_focused),
                );
                positions.insert(
                    format!("tab:{}", tab.panel_id),
                    [
                        cursor_x,
                        leaf.y + TAB_TOP_GAP,
                        width,
                        (acacia_editor_theme::TAB_HEIGHT - TAB_TOP_GAP).max(1.0),
                    ],
                );
                cursor_x += width + TAB_GAP;
            }
        }
        let changed = collections.publish(commands, document, "dock-tabs", tabs);
        if let Some(view) = elements.get("dock-tabs") {
            for leaf in &frame.leaves {
                for tab in &leaf.tabs {
                    let key = format!("tab:{}", tab.panel_id);
                    self.items
                        .request(commands, view, key, &tab.panel_id, "dock-tab", changed);
                }
            }
        }
        let splitters = frame
            .splitters
            .iter()
            .enumerate()
            .map(|(index, splitter)| {
                // The handle takes the pointer across a band wider than its
                // gutter, centred on it, as Slint's split handle does.
                let rect = &splitter.rect;
                let hit = acacia_editor_theme::SPLITTER_HIT_SIZE;
                positions.insert(
                    format!("splitter:{index}"),
                    if splitter.vertical {
                        [rect.x - (hit - rect.width) / 2.0, rect.y, hit, rect.height]
                    } else {
                        [rect.x, rect.y - (hit - rect.height) / 2.0, rect.width, hit]
                    },
                );
                UiCollectionRow::new(index.to_string())
                    .text("class", if splitter.vertical { "vertical" } else { "horizontal" })
            })
            .collect();
        let changed = collections.publish(commands, document, "dock-splitters", splitters);
        if let Some(view) = elements.get("dock-splitters") {
            for index in 0..frame.splitters.len() {
                let key = format!("splitter:{index}");
                self.items
                    .request(commands, view, key, &index.to_string(), "dock-splitter", changed);
            }
        }
        let extensions = frame
            .leaves
            .iter()
            .filter(|leaf| !leaf.empty && !super::PANEL_ELEMENTS.iter().any(|(id, _)| *id == leaf.selected_panel))
            .collect::<Vec<_>>();
        let rows = extensions
            .iter()
            .map(|leaf| {
                let id = &leaf.selected_panel;
                positions.insert(
                    format!("extension:{id}"),
                    [
                        leaf.x,
                        leaf.y + acacia_editor_theme::TAB_HEIGHT,
                        leaf.w,
                        (leaf.h - acacia_editor_theme::TAB_HEIGHT).max(0.0),
                    ],
                );
                let error = windows
                    .iter()
                    .find(|window| &window.id == id)
                    .and_then(|window| window.error.as_deref());
                UiCollectionRow::new(id)
                    .text("id", id)
                    .text("error", error.unwrap_or_default())
                    .flag("failed", error.is_some())
            })
            .collect();
        let changed = collections.publish(commands, document, "dock-extensions", rows);
        if let Some(view) = elements.get("dock-extensions") {
            for leaf in extensions {
                let id = &leaf.selected_panel;
                self.items
                    .request(commands, view, format!("extension:{id}"), id, "dock-extension", changed);
            }
        }
        self.items.retain(commands, |key, element, commands| {
            if let Some(position) = positions.get(key) {
                set_rect(commands, element, *position);
                true
            } else {
                false
            }
        });
        for (panel, authored) in super::PANEL_ELEMENTS {
            if let Some(element) = elements.get(authored) {
                let leaf = frame.leaves.iter().find(|leaf| leaf.selected_panel == panel);
                commands.set_visible(element, leaf.is_some());
                if let Some(leaf) = leaf {
                    set_rect(
                        commands,
                        element,
                        [
                            leaf.x,
                            leaf.y + acacia_editor_theme::TAB_HEIGHT,
                            leaf.w,
                            (leaf.h - acacia_editor_theme::TAB_HEIGHT).max(0.0),
                        ],
                    );
                }
            }
        }
        if let Some(element) = elements.get("dock-drop") {
            commands.set_visible(element, frame.drop_rect.is_some());
            if let Some(rect) = frame.drop_rect {
                set_rect(commands, element, rect);
            }
        }
        if let Some(element) = elements.get("dock-avatar") {
            commands.set_visible(element, frame.avatar.is_some());
            if let Some(avatar) = &frame.avatar {
                // The pointer sits just inside the avatar's top-left corner.
                let [x, y] = avatar.pointer;
                set_rect(commands, element, [x - 12.0, y - 12.0, AVATAR_SIZE, AVATAR_SIZE]);
                crate::presentation::text(commands, document, "dock-avatar-title", &avatar.title);
            }
        }
        self.focused_panel = focused_panel.map(str::to_owned);
        self.playing = playing;
        self.frame = Some(frame.clone());
    }
}

/// The width of a floating window's tab, which Slint's floating window fixes.
const FLOATING_TAB_WIDTH: f32 = 180.0;
/// The side of the square a dragged tab shows under the pointer.
const AVATAR_SIZE: f32 = 72.0;

/// What a tab says while the pointer rests on it, as Slint's tab does: the
/// open tab is the handle that drags its panel, another one is chosen by a
/// click, and the tab of a floating window names the panel it carries.
fn tab_tooltip(owner: &DockWindow, tab: &DockTab) -> String {
    match (owner, tab.active) {
        (DockWindow::Floating(_), _) => tab.title.clone(),
        (_, true) => format!("Drag to dock {}", tab.title),
        (_, false) => format!("Select {}", tab.title),
    }
}

/// What the redock button of a floating window says it does.
fn redock_tooltip(frame: &DockFrame) -> String {
    let DockWindow::Floating(panel) = &frame.owner else {
        return String::new();
    };
    frame
        .leaves
        .iter()
        .flat_map(|leaf| &leaf.tabs)
        .find(|tab| &tab.panel_id == panel)
        .map(|tab| format!("Dock {} back into the main window", tab.title))
        .unwrap_or_default()
}

/// Places `element` on `rect` with its edges on whole pixels. The dock
/// solves leaves to fractions of a pixel, while Slint places each panel on
/// a whole pixel; the snap keeps a panel's content, its text included, on
/// the pixels Slint draws it on.
fn set_rect(commands: &mut impl SetStyle, element: UiElementId, rect: [f32; 4]) {
    let [x, y, w, h] = rect;
    let (left, top) = (x.round(), y.round());
    let rect = [left, top, (x + w).round() - left, (y + h).round() - top];
    crate::presentation::set_px_rect(commands, element, rect);
}
