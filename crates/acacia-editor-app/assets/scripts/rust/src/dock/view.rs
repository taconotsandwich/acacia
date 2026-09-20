use std::collections::BTreeMap;

use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionKind, UiActionPayloadData, UiCommandId, UiCommandResultValueData, UiDocumentInstanceId,
    UiElementId, UiLengthPercentage, UiStyleValue, UiStyleValueData,
};
use acacia_ui_controls::pointer::{Effect, Event, PointerGesture, Policy};

use super::{DockAction, DockFrame, DockRequest, EditorDock};
use crate::{
    collections::{Collections, Row},
    elements::Elements,
};

#[derive(Clone, Default)]
pub struct DockView {
    document: Option<(UiDocumentInstanceId, u32)>,
    frame: Option<DockFrame>,
    pending: Vec<(String, UiCommandId)>,
    items: BTreeMap<String, UiElementId>,
    gesture: PointerGesture,
    splitter: Option<bool>,
    pointer_terminal: bool,
}

impl DockView {
    pub fn begin_frame(&mut self) {
        self.pointer_terminal = false;
    }

    pub fn matches(&self, frame: Option<&DockFrame>) -> bool {
        self.frame.as_ref() == frame
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        let mut found = Vec::new();
        self.pending.retain(|(key, command)| {
            let Some(result) = snapshot.result(*command) else {
                return true;
            };
            if let Ok(UiCommandResultValueData::Element(element)) = result.value.data() {
                self.items.insert(key.clone(), element);
                found.push(element);
            }
            false
        });
        found
    }

    pub fn handle(&mut self, event: &UiActionEvent, dock: &mut EditorDock) -> bool {
        let action = match (event.authored_id(), event.payload()) {
            ("dock-tab", Some(UiActionPayloadData::Pointer(pointer))) => {
                let transition = match event.kind() {
                    UiActionKind::PointerDown
                        if pointer.button == acacia_ui_api::UiPointerButton::Primary =>
                    {
                        Event::Press
                    }
                    UiActionKind::PointerMove => Event::Move,
                    UiActionKind::PointerUp
                        if pointer.button == acacia_ui_api::UiPointerButton::Primary =>
                    {
                        Event::Release
                    }
                    UiActionKind::PointerCancel => Event::Cancel,
                    _ => return false,
                };
                let Some(panel) = event.item_text_key() else {
                    return false;
                };
                let position = [pointer.window_x, pointer.window_y];
                self.pointer_terminal = transition == Event::Release;
                match self
                    .gesture
                    .transition(transition, panel, position, true, Policy::DOCK)
                {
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
                event
                    .item_text_key()
                    .map(|panel| DockAction::Select(panel.to_owned()))
            }
            ("dock-float", Some(UiActionPayloadData::Command(_))) => event
                .item_text_key()
                .map(|panel| DockAction::Float(panel.to_owned())),
            ("dock-close", Some(UiActionPayloadData::Command(_))) => event
                .item_text_key()
                .map(|panel| DockAction::Toggle(panel.to_owned())),
            ("dock-reset", Some(UiActionPayloadData::Command(_))) => Some(DockAction::Reset),
            ("dock-redock", Some(UiActionPayloadData::Command(_))) => {
                self.frame.as_ref().and_then(|frame| match &frame.owner {
                    acacia_editor::dock::controller::DockWindow::Floating(panel) => {
                        Some(DockAction::Redock(panel.clone()))
                    }
                    _ => None,
                })
            }
            ("dock-splitter", Some(UiActionPayloadData::Pointer(pointer))) => {
                let index = event
                    .item_text_key()
                    .and_then(|key| key.parse::<usize>().ok());
                let Some(splitter) =
                    index.and_then(|index| self.frame.as_ref()?.splitters.get(index))
                else {
                    return false;
                };
                let origin = dock
                    .bounds
                    .get(&event.window())
                    .copied()
                    .unwrap_or_default();
                let cursor = if splitter.vertical {
                    pointer.window_x - origin[0]
                } else {
                    pointer.window_y - origin[1]
                };
                match event.kind() {
                    UiActionKind::PointerDown
                        if pointer.button == acacia_ui_api::UiPointerButton::Primary =>
                    {
                        self.splitter = Some(splitter.vertical);
                        Some(DockAction::BeginSplitterDrag {
                            index: index.unwrap(),
                            cursor,
                        })
                    }
                    UiActionKind::PointerMove if self.splitter.is_some() => {
                        Some(DockAction::MoveSplitterDrag(cursor))
                    }
                    UiActionKind::PointerUp | UiActionKind::PointerCancel
                        if self.splitter.take().is_some() =>
                    {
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

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        frame: &DockFrame,
        elements: &Elements,
        collections: &mut Collections,
    ) {
        let remounted = self.document != Some((document, generation));
        if remounted {
            for element in self.items.values() {
                commands.release_access(*element);
            }
            self.items.clear();
            self.pending.clear();
            self.gesture = PointerGesture::default();
            self.document = Some((document, generation));
        }
        let floating = matches!(
            frame.owner,
            acacia_editor::dock::controller::DockWindow::Floating(_)
        );
        crate::presentation::flag(commands, document, "main-window", !floating);
        crate::presentation::flag(commands, document, "floating-window", floating);
        let mut positions = BTreeMap::new();
        let mut tabs = Vec::new();
        for leaf in &frame.leaves {
            let width = acacia_editor_theme::TAB_WIDTH
                .min((leaf.w / leaf.tabs.len().max(1) as f32).max(56.0));
            for (index, tab) in leaf.tabs.iter().enumerate() {
                tabs.push(
                    Row::new(&tab.panel_id)
                        .text(
                            "title",
                            if width < 88.0 {
                                &tab.short_title
                            } else {
                                &tab.title
                            },
                        )
                        .text("class", if tab.active { "active" } else { "" }),
                );
                positions.insert(
                    format!("tab:{}", tab.panel_id),
                    [
                        leaf.x + index as f32 * width,
                        leaf.y,
                        width,
                        acacia_editor_theme::TAB_HEIGHT,
                    ],
                );
            }
        }
        let changed = collections.publish(commands, document, "dock-tabs", tabs);
        if let Some(view) = elements.get("dock-tabs") {
            for leaf in &frame.leaves {
                for tab in &leaf.tabs {
                    let key = format!("tab:{}", tab.panel_id);
                    if (changed || !self.items.contains_key(&key))
                        && !self.pending.iter().any(|(pending, _)| pending == &key)
                    {
                        let item = commands.text_key(&tab.panel_id);
                        self.pending
                            .push((key, commands.find_collection_item(view, item, "dock-tab")));
                    }
                }
            }
        }
        let splitters = frame
            .splitters
            .iter()
            .enumerate()
            .map(|(index, splitter)| {
                positions.insert(
                    format!("splitter:{index}"),
                    [
                        splitter.rect.x,
                        splitter.rect.y,
                        splitter.rect.w,
                        splitter.rect.h,
                    ],
                );
                Row::new(index.to_string()).text(
                    "class",
                    if splitter.vertical {
                        "vertical"
                    } else {
                        "horizontal"
                    },
                )
            })
            .collect();
        let changed = collections.publish(commands, document, "dock-splitters", splitters);
        if let Some(view) = elements.get("dock-splitters") {
            for index in 0..frame.splitters.len() {
                let key = format!("splitter:{index}");
                if (changed || !self.items.contains_key(&key))
                    && !self.pending.iter().any(|(pending, _)| pending == &key)
                {
                    let item = commands.text_key(&index.to_string());
                    self.pending.push((
                        key,
                        commands.find_collection_item(view, item, "dock-splitter"),
                    ));
                }
            }
        }
        self.items.retain(|key, element| {
            if let Some(position) = positions.get(key) {
                set_rect(commands, *element, *position);
                true
            } else {
                commands.release_access(*element);
                false
            }
        });
        for (panel, authored) in super::PANEL_ELEMENTS {
            if let Some(element) = elements.get(authored) {
                let leaf = frame
                    .leaves
                    .iter()
                    .find(|leaf| leaf.selected_panel == panel);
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
        self.frame = Some(frame.clone());
    }
}

fn set_rect(commands: &mut UiPresentationCommands, element: UiElementId, rect: [f32; 4]) {
    for (property, value) in ["left", "top", "width", "height"].into_iter().zip(rect) {
        commands.set_style(
            element,
            acacia_ui::longhand_id(property).unwrap(),
            UiStyleValue::new(UiStyleValueData::LengthPercentage(UiLengthPercentage::px(
                value,
            ))),
        );
    }
}
