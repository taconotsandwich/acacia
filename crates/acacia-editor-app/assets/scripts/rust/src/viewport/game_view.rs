use acacia_editor::{
    play::{PlayCursor, PlayCursorIcon},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{
    UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands,
    UiPresentationSnapshot,
};
use acacia_ui_api::{
    UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase,
    UiLengthPercentage, UiPropertyValue, UiPropertyValueData, UiValueData,
};

use crate::{
    combo::ComboList,
    elements::Elements,
    presentation::{flag, text},
};

mod custom;
mod scale;

/// Slint's Game View toolbar: the preview profile combo, whose list opens
/// under it as Slint's combo list does, and the camera stats toggle.
#[derive(Clone, Default)]
pub(crate) struct GameView {
    list: ComboList,
    custom: custom::CustomEditor,
    scale: scale::ScaleControl,
    /// Whether the camera stats show over the frame.
    stats: bool,
    /// The stage size the frame was last fitted to.
    stage: Option<[f32; 3]>,
    /// The game's cursor the frame last showed, while the Game View has the
    /// keyboard.
    cursor: Option<PlayCursor>,
    /// What held the keyboard when Play gave it to the frame, until Play
    /// ends.
    before_play: Option<Option<UiElementId>>,
}

impl GameView {
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        snapshot: &UiPresentationSnapshot,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if let Some(result) = self.scale.handle(event, self.stage, session) {
            return Some(result);
        }
        if let Some(result) = self.custom.handle(event, session) {
            return Some(result);
        }
        match (event.authored_id(), event.what(), event.payload()) {
            ("game-profile", (UiEventId::Command, UiEventPhase::End), _) => {
                self.list.ask(event, Some(snapshot))
            }
            ("game-profile-popup", (UiEventId::Popup, UiEventPhase::End), _) => self.list.close(),
            ("game-profile-option", (UiEventId::Command, UiEventPhase::End), _) => {
                self.list.close();
                if let Some(result) = event
                    .item_text_key()
                    .and_then(|key| self.custom.menu(key, session))
                {
                    return Some(result);
                }
                let index = event
                    .item_text_key()
                    .and_then(|key| key.parse::<i32>().ok());
                let Some(index) = index else {
                    return Some(Ok(()));
                };
                return Some(
                    session
                        .with_services(move |services| {
                            if services
                                .render()
                                .set_game_view_profile(&mut services.session().borrow_mut(), index)
                            {
                                Ok(())
                            } else {
                                Err("Unknown Game View profile".into())
                            }
                        })
                        .unwrap_or_else(|| Err("Editor viewport services are unavailable".into())),
                );
            }
            ("game-stats", _, Some(UiActionPayloadData::Value(value))) => {
                let UiValueData::Boolean(value) = value.data().ok()? else {
                    return None;
                };
                self.stats = value.get();
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    /// Publish the toolbar and what the frame shows.
    /// `camera` is the status the Game View camera last reported, empty
    /// until it renders. `cursor` is the one the game asks for while the Game
    /// View has the keyboard: the toolbar tells how to free it while the game
    /// holds it, so nothing covers the game's frame, and the pointer takes
    /// the game's shape over the frame.
    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        camera: &str,
        cursor: Option<PlayCursor>,
        rows: &mut UiCollectionRows,
        elements: &Elements,
    ) {
        self.cursor = cursor;
        flag(
            commands,
            document,
            "game-cursor-hint",
            cursor.is_some_and(|cursor| cursor.is_held()),
        );
        if let Some(frame) = elements.get("game-input") {
            let property = acacia_ui_style::longhand_id("cursor").unwrap();
            match cursor.and_then(|cursor| css_cursor(cursor.icon)) {
                Some(shape) => commands.set(
                    frame,
                    property,
                    UiPropertyValue::new(UiPropertyValueData::Keyword(
                        acacia_ui_style::keyword_identity(shape),
                    )),
                ),
                None => commands.clear(frame, property),
            };
        }
        let index = snapshot.presentation.game_view.profile_index;
        let labels = snapshot
            .presentation
            .game_view
            .labels(snapshot.player_window_size);
        let mut options: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(row, label)| {
                let current = i32::try_from(row).is_ok_and(|row| row == index);
                UiCollectionRow::new(row.to_string())
                    .text("label", label)
                    .text("state", if current { "current" } else { "" })
                    .flag("enabled", true)
            })
            .collect();
        options.extend(custom::menu_rows(&snapshot.presentation.game_view));
        rows.publish(commands, document, "game-profiles", options);
        let label = usize::try_from(index)
            .ok()
            .and_then(|index| labels.get(index));
        text(
            commands,
            document,
            "game-profile-label",
            label.map_or("", String::as_str),
        );
        let playing = snapshot.play_session_state.is_active();
        text(
            commands,
            document,
            "game-key-claims",
            if playing { "*" } else { "" },
        );
        let status = match (camera.is_empty(), playing) {
            (false, _) => camera,
            (true, true) => "Play preview waiting for a frame",
            (true, false) => "Edit preview waiting for a frame",
        };
        text(commands, document, "game-camera-status", status);
        flag(commands, document, "game-empty-shown", camera.is_empty());
        text(
            commands,
            document,
            "game-empty",
            if playing {
                "Waiting for a game frame."
            } else {
                "No game frame yet. Enter Play or build runtime assets."
            },
        );
        flag(commands, document, "game-stats", self.stats);
        text(commands, document, "game-stats-status", camera);
        text(
            commands,
            document,
            "game-stats-input",
            if playing {
                "Runtime input active"
            } else {
                "Runtime input idle"
            },
        );
        self.list.show(
            commands,
            elements.get("game-profile"),
            elements.get("game-profile-popup"),
            labels.len() + 3,
        );
        self.custom.publish(commands, document, elements);
    }

    /// Give the frame the keyboard once Play shows it, as Unity's Game View
    /// takes focus on entering Play, so the game starts focused. Once Play
    /// ends the keyboard goes back to what held it before, unless a press
    /// during Play took it from the frame.
    pub fn focus_play(
        &mut self,
        commands: &mut UiPresentationCommands,
        elements: &Elements,
        window: u64,
        focused: Option<UiElementId>,
        playing: bool,
        live: bool,
    ) {
        let Some(frame) = elements.get("game-input") else {
            return;
        };
        if playing {
            // A frame not yet laid out would lose the keyboard as it took it.
            if live && self.before_play.is_none() {
                self.before_play = Some(focused);
                commands.focus(frame);
            }
        } else if let Some(before) = self.before_play.take()
            && focused == Some(frame)
            && before != Some(frame)
        {
            // What had the keyboard may be hidden now, behind the Game
            // View's tab, and then nothing keeps it.
            commands.clear_focus(window);
            if let Some(before) = before {
                commands.focus(before);
            }
        }
    }

    /// Whether the frame shows, laid out, where it can hold the keyboard.
    pub fn live(snapshot: &UiPresentationSnapshot, elements: &Elements) -> bool {
        elements
            .get("game-input")
            .is_some_and(|frame| super::keyboard::is_live(snapshot, frame))
    }

    /// The size of the stage the frame is fitted into, once laid out.
    pub fn stage(
        snapshot: Option<&UiPresentationSnapshot>,
        elements: &Elements,
        display_scale: f32,
    ) -> Option<[f32; 3]> {
        let rect = snapshot?.element(elements.get("game-stage")?)?.rect.get()?;
        Some([rect.width.get(), rect.height.get(), display_scale])
    }

    /// Whether the frame was last fitted to a stage of this size.
    pub fn fitted(&self, stage: Option<[f32; 3]>) -> bool {
        self.stage == stage
    }

    /// Whether the frame last showed `cursor`, the game's.
    pub fn shows(&self, cursor: Option<PlayCursor>) -> bool {
        self.cursor == cursor
    }

    pub fn pan_wheel(&self, session: &SessionHandle, delta: [f32; 2]) {
        if let Some(stage) = self.stage {
            let _ = scale::pan(session, stage, delta.map(|value| value * stage[2]));
        }
    }

    pub fn fit(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        stage: Option<[f32; 3]>,
        elements: &Elements,
    ) {
        self.stage = stage;
        self.scale
            .publish(commands, document, snapshot, stage, elements);
        let Some(frame) = elements.get("game-input") else {
            return;
        };
        let rect = stage.map(|stage| {
            let geometry = scale::geometry(
                &snapshot.presentation.game_view,
                snapshot.player_window_size,
                stage,
            );
            let size = geometry.size.map(|value| value.round() / stage[2]);
            [
                (stage[0] - size[0]) / 2.0 + geometry.pan[0] / stage[2],
                (stage[1] - size[1]) / 2.0 + geometry.pan[1] / stage[2],
                size[0],
                size[1],
            ]
        });
        for (axis, name) in ["left", "top", "width", "height"].into_iter().enumerate() {
            let property = acacia_ui_style::longhand_id(name).unwrap();
            if let Some(rect) = rect {
                commands.set(
                    frame,
                    property,
                    UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
                        UiLengthPercentage::px(rect[axis]),
                    )),
                );
            } else {
                commands.clear(frame, property);
            }
        }
    }
}

/// The CSS shape the pointer takes over the frame for the game's `icon`, or
/// none for the arrow the frame shows anyway.
fn css_cursor(icon: PlayCursorIcon) -> Option<&'static str> {
    Some(match icon {
        PlayCursorIcon::Default => return None,
        PlayCursorIcon::Pointer => "pointer",
        PlayCursorIcon::Text => "text",
        PlayCursorIcon::Crosshair => "crosshair",
        PlayCursorIcon::Move => "move",
        PlayCursorIcon::Grab => "grab",
        PlayCursorIcon::Grabbing => "grabbing",
        PlayCursorIcon::NotAllowed => "not-allowed",
        PlayCursorIcon::Wait => "wait",
        PlayCursorIcon::Progress => "progress",
        PlayCursorIcon::Help => "help",
        PlayCursorIcon::EwResize => "ew-resize",
        PlayCursorIcon::NsResize => "ns-resize",
        PlayCursorIcon::NeswResize => "nesw-resize",
        PlayCursorIcon::NwseResize => "nwse-resize",
        PlayCursorIcon::ColResize => "col-resize",
        PlayCursorIcon::RowResize => "row-resize",
    })
}
