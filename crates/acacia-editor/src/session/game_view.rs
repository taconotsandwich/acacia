use super::EditorSession;
use crate::presentation::{game_view::GameViewScale, GameViewSize};

impl EditorSession {
    fn game_view_state_path(&self) -> Option<std::path::PathBuf> {
        if self.project_path().is_empty() {
            return None;
        }
        self.workspace.state.user_paths().map(|paths| {
            paths
                .scene_view_file(std::path::Path::new(self.project_path()))
                .with_file_name("game-view.toml")
        })
    }

    pub(super) fn load_game_view_settings(&mut self) {
        self.presentation.game_view = Default::default();
        let Some(path) = self.game_view_state_path() else {
            return;
        };
        match crate::presentation::game_view::storage::load(
            &path,
            self.workspace.player_window_size(),
        ) {
            Ok((view, dropped)) => {
                self.presentation.game_view = view;
                if !dropped.is_empty() {
                    self.push_console_entry(crate::state::ConsoleEntry::error(
                        format!(
                            "Dropped invalid saved Game View entries: {}",
                            dropped.join("; ")
                        ),
                        "game view",
                    ));
                }
            }
            Err(error) => self.push_console_entry(crate::state::ConsoleEntry::error(
                format!("Rejected saved Game View state: {error}"),
                "game view",
            )),
        }
    }

    fn save_game_view_settings(&mut self) {
        let Some(path) = self.game_view_state_path() else {
            return;
        };
        if let Err(error) = crate::presentation::game_view::storage::save(
            &path,
            &self.presentation.game_view,
            self.workspace.player_window_size(),
        ) {
            self.push_console_entry(crate::state::ConsoleEntry::error(
                format!("Could not save Game View state: {error}"),
                "game view",
            ));
        }
    }

    pub fn set_game_view_profile(&mut self, index: i32) -> Result<(), String> {
        if !usize::try_from(index).is_ok_and(|index| index < self.game_view_sizes().len()) {
            return Err("Unknown Game View size".into());
        }
        self.presentation.game_view.profile_index = index;
        self.presentation.game_view.pan = [0.0; 2];
        self.save_game_view_settings();
        self.publish_snapshot();
        Ok(())
    }

    pub fn set_game_view_scale(&mut self, scale: GameViewScale) -> Result<(), String> {
        scale.validate()?;
        self.presentation.game_view.scale = scale;
        if scale == GameViewScale::Fit {
            self.presentation.game_view.pan = [0.0; 2];
        }
        self.save_game_view_settings();
        self.publish_snapshot();
        Ok(())
    }

    pub fn upsert_game_view_custom(
        &mut self,
        index: Option<i32>,
        label: &str,
        size: GameViewSize,
    ) -> Result<(), String> {
        let index = self
            .presentation
            .game_view
            .upsert_custom(index, label, size)?;
        self.presentation.game_view.profile_index = index;
        self.presentation.game_view.pan = [0.0; 2];
        self.save_game_view_settings();
        self.publish_snapshot();
        Ok(())
    }

    pub fn remove_game_view_custom(&mut self, index: i32) -> Result<(), String> {
        self.presentation.game_view.remove_custom(index)?;
        self.presentation.game_view.pan = [0.0; 2];
        self.save_game_view_settings();
        self.publish_snapshot();
        Ok(())
    }
}
