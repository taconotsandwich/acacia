use acacia_core::Entity;
use acacia_editor::{play::PlayCursor, session::SessionPlayError, state::EditorPanelSnapshot};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::UIEvent;
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};

use crate::{
    combo::ComboList,
    play_games,
    presentation::{flag, rect, text},
    ui_event,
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
    before_play: Option<Option<Entity>>,
    /// Whether the frame is to take the keyboard for the game it shows since
    /// a person chose it.
    takes_keyboard: bool,
}

impl GameView {
    pub fn handle(
        &mut self,
        event: &UIEvent,
        doc: &Document<'_>,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if let Some(result) = self.scale.handle(event, self.stage, session) {
            return Some(result);
        }
        if let Some(result) = self.custom.handle(event, session) {
            return Some(result);
        }
        match (event.authored_id(), event.event_type()) {
            ("game-profile", "command") => self.list.ask(event, Some(doc)),
            ("game-profile-popup", "toggle") if ui_event::is_popup_close(event) => self.list.close(),
            ("game-profile-option", "command") => {
                self.list.close();
                if let Some(result) = ui_event::item_text_key(event).and_then(|key| self.custom.menu(key, session)) {
                    return Some(result);
                }
                let index = ui_event::item_text_key(event).and_then(|key| key.parse::<i32>().ok());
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
                                Err(crate::actions::ShellActionError::refused("Unknown Game View profile"))
                            }
                        })
                        .unwrap_or(Err(crate::actions::ShellActionError::ViewportServicesUnavailable)),
                );
            }
            ("game-tab", "command") => {
                let game = ui_event::item_text_key(event)?.to_owned();
                return Some(self.show(|| play_games::focus(session, game)));
            }
            ("game-stats", _) => {
                self.stats = ui_event::boolean(event)?;
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    /// Show the running game `direction` leads to.
    pub fn show_beside(
        &mut self,
        session: &SessionHandle,
        direction: play_games::Direction,
    ) -> Result<(), crate::actions::ShellActionError> {
        self.show(|| play_games::focus_beside(session, direction))
    }

    /// Show the game `focus` gives the focus, and give its frame the
    /// keyboard, as entering Play does.
    fn show(
        &mut self,
        focus: impl FnOnce() -> Result<(), crate::actions::ShellActionError>,
    ) -> Result<(), crate::actions::ShellActionError> {
        focus()?;
        self.takes_keyboard = true;
        Ok(())
    }

    /// Publish the toolbar, the games' tabs and what the frame shows.
    /// `camera` is the status the Game View camera last reported, empty
    /// until it renders. `cursor` is the one the game asks for while the Game
    /// View has the keyboard: the toolbar tells how to free it while the game
    /// holds it, so nothing covers the game's frame, and the pointer takes
    /// the game's shape over the frame.
    pub fn publish(
        &mut self,
        doc: &Document<'_>,
        snapshot: &EditorPanelSnapshot,
        camera: &str,
        cursor: Option<PlayCursor>,
        rows: &mut UICollectionRows,
    ) {
        self.cursor = cursor;
        flag(doc, "game-cursor-hint", cursor.is_some_and(|cursor| cursor.is_held()));
        self.publish_input_class(doc);
        let index = snapshot.presentation.game_view.profile_index;
        let labels = snapshot.presentation.game_view.labels(snapshot.player_window_size);
        let mut options: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(row, label)| {
                let current = i32::try_from(row).is_ok_and(|row| row == index);
                UICollectionRow::new(row.to_string())
                    .text("label", label)
                    .text("state", if current { "current" } else { "" })
                    .flag("enabled", true)
            })
            .collect();
        options.extend(custom::menu_rows(&snapshot.presentation.game_view));
        rows.publish(doc, "game-profiles", options);
        let label = usize::try_from(index).ok().and_then(|index| labels.get(index));
        text(doc, "game-profile-label", label.map_or("", String::as_str));
        publish_tabs(doc, snapshot, rows);
        let playing = snapshot.play_session_state.is_active();
        // A game without a window shows no frame and hears nothing of the
        // Game View, so the frame of the game before it is not shown for it.
        let windowless = play_games::focused(snapshot).is_some_and(|game| !game.has_window());
        let no_picture = windowless.then(|| SessionPlayError::GameHasNoPicture.to_string());
        let camera = no_picture.as_deref().unwrap_or(camera);
        text(doc, "game-key-claims", if playing && !windowless { "*" } else { "" });
        let status = match (camera.is_empty(), playing) {
            (false, _) => camera,
            (true, true) => "Play preview waiting for a frame",
            (true, false) => "Edit preview waiting for a frame",
        };
        text(doc, "game-camera-status", status);
        text(doc, "game-surface-class", if windowless { "hidden" } else { "" });
        flag(doc, "game-empty-shown", camera.is_empty() || windowless);
        text(
            doc,
            "game-empty",
            no_picture.as_deref().unwrap_or(if playing {
                "Waiting for a game frame."
            } else {
                "No game frame yet. Enter Play or build runtime assets."
            }),
        );
        flag(doc, "game-stats", self.stats);
        text(doc, "game-stats-status", camera);
        text(
            doc,
            "game-stats-input",
            if playing && !windowless {
                "Runtime input active"
            } else {
                "Runtime input idle"
            },
        );
        self.list.show(
            doc,
            "game-profile-popup",
            doc.get_element_by_id("game-profile").map(|el| el.entity()),
            doc.get_element_by_id("game-profile-popup").map(|el| el.entity()),
            labels.len() + 3,
        );
        self.custom.publish(doc);
    }

    /// Give the frame the keyboard once Play shows it, as Unity's Game View
    /// takes focus on entering Play, so the game starts focused, and once
    /// more when a person chooses another game there. Once Play ends the
    /// keyboard goes back to what held it before, unless a press during Play
    /// took it from the frame.
    pub fn focus_play(&mut self, doc: &Document<'_>, focused: Option<Entity>, playing: bool, live: bool) {
        let chosen = std::mem::take(&mut self.takes_keyboard);
        let Some(frame_el) = doc.get_element_by_id("game-input") else {
            return;
        };
        let frame = frame_el.entity();
        if playing {
            // A frame not yet laid out would lose the keyboard as it took it.
            if live && (chosen || self.before_play.is_none()) {
                self.before_play.get_or_insert(focused);
                let _ = frame_el.focus();
            }
        } else if let Some(before) = self.before_play.take()
            && focused == Some(frame)
            && before != Some(frame)
        {
            // What had the keyboard may be hidden now, behind the Game
            // View's tab, and then nothing keeps it.
            let _ = doc.clear_focus();
            if let Some(before) = before.and_then(|entity| doc.get_element(entity)) {
                let _ = before.focus();
            }
        }
    }

    /// Whether the frame shows, laid out, where it can hold the keyboard.
    pub fn live(doc: &Document<'_>) -> bool {
        doc.get_element_by_id("game-input")
            .is_some_and(|frame| super::keyboard::is_live(doc, frame.entity()))
    }

    /// The size of the stage the frame is fitted into, once laid out.
    pub fn stage(doc: &Document<'_>, display_scale: f32) -> Option<[f32; 3]> {
        let rect = crate::presentation::element_rect_by_id(doc, "game-stage")?;
        Some([rect.width, rect.height, display_scale])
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

    pub fn fit(&mut self, doc: &Document<'_>, snapshot: &EditorPanelSnapshot, stage: Option<[f32; 3]>) {
        self.stage = stage;
        self.scale.publish(doc, snapshot, stage);
        if let Some(stage) = stage {
            let geometry = scale::geometry(&snapshot.presentation.game_view, snapshot.player_window_size, stage);
            let size = geometry.size.map(|value| value.round() / stage[2]);
            let bounds = [
                ((stage[0] - size[0]) / 2.0 + geometry.pan[0] / stage[2]).round(),
                ((stage[1] - size[1]) / 2.0 + geometry.pan[1] / stage[2]).round(),
                size[0],
                size[1],
            ];
            rect(doc, "game-input", bounds);
        }
        self.publish_input_class(doc);
    }

    fn publish_input_class(&self, doc: &Document<'_>) {
        let cursor = self.cursor.and_then(|cursor| css_cursor(cursor.icon));
        let class = match (self.stage.is_some(), cursor) {
            (true, Some(shape)) => format!("fitted cursor-{shape}"),
            (true, None) => "fitted".into(),
            (false, Some(shape)) => format!("cursor-{shape}"),
            (false, None) => String::new(),
        };
        text(doc, "game-input-class", &class);
    }
}

/// Publish one tab for each game with a window while Play has several games,
/// in the order of their plan. Only a tab of a game that runs shows it.
fn publish_tabs(doc: &Document<'_>, snapshot: &EditorPanelSnapshot, rows: &mut UICollectionRows) {
    let focused = play_games::focused(snapshot).map(|game| game.name.as_str());
    let tabs: Vec<_> = snapshot
        .play_instances
        .iter()
        .filter(|game| play_games::several(snapshot) && game.has_window())
        .map(|game| {
            let absence = play_games::absence(game);
            UICollectionRow::new(game.name.as_str())
                .text("name", &game.name)
                .text("state", absence)
                .text(
                    "class",
                    if focused == Some(game.name.as_str()) {
                        "current"
                    } else {
                        ""
                    },
                )
                .flag("absent", !absence.is_empty())
        })
        .collect();
    flag(doc, "game-tabs-shown", !tabs.is_empty());
    rows.publish(doc, "game-tabs", tabs);
}

/// The CSS shape the pointer takes over the frame for the game's `icon`, or
/// none for the arrow the frame shows anyway.
fn css_cursor(icon: acacia_window::CursorIcon) -> Option<&'static str> {
    use acacia_window::CursorIcon;
    Some(match icon {
        CursorIcon::Default | CursorIcon::Hidden => return None,
        CursorIcon::Pointer => "pointer",
        CursorIcon::Text => "text",
        CursorIcon::Crosshair => "crosshair",
        CursorIcon::Move => "move",
        CursorIcon::Grab => "grab",
        CursorIcon::Grabbing => "grabbing",
        CursorIcon::NotAllowed => "not-allowed",
        CursorIcon::Wait => "wait",
        CursorIcon::Progress => "progress",
        CursorIcon::Help => "help",
        CursorIcon::EwResize => "ew-resize",
        CursorIcon::NsResize => "ns-resize",
        CursorIcon::NeswResize => "nesw-resize",
        CursorIcon::NwseResize => "nwse-resize",
        CursorIcon::ColResize => "col-resize",
        CursorIcon::RowResize => "row-resize",
    })
}
