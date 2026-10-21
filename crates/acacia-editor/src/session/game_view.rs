use super::EditorSession;
use crate::presentation::{game_view::GameViewScale, GameViewSize};

impl EditorSession {
    pub fn set_game_view_profile(&mut self, index: i32) -> Result<(), String> {
        if !usize::try_from(index).is_ok_and(|index| index < self.game_view_sizes().len()) {
            return Err("Unknown Game View size".into());
        }
        self.presentation.game_view.profile_index = index;
        self.presentation.game_view.pan = [0.0; 2];
        self.publish_snapshot();
        Ok(())
    }

    pub fn set_game_view_scale(&mut self, scale: GameViewScale) -> Result<(), String> {
        scale.validate()?;
        self.presentation.game_view.scale = scale;
        if scale == GameViewScale::Fit {
            self.presentation.game_view.pan = [0.0; 2];
        }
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
        self.publish_snapshot();
        Ok(())
    }

    pub fn remove_game_view_custom(&mut self, index: i32) -> Result<(), String> {
        self.presentation.game_view.remove_custom(index)?;
        self.presentation.game_view.pan = [0.0; 2];
        self.publish_snapshot();
        Ok(())
    }
}
