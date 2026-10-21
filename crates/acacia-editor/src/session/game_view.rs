use super::EditorSession;
use crate::presentation::GameViewSize;

impl EditorSession {
    pub fn upsert_game_view_custom(&mut self, index: Option<i32>, label: &str, size: GameViewSize) -> Result<(), String> {
        let index = self.presentation.game_view.upsert_custom(index, label, size)?;
        self.presentation.game_view.profile_index = index;
        self.publish_snapshot();
        Ok(())
    }

    pub fn remove_game_view_custom(&mut self, index: i32) -> Result<(), String> {
        self.presentation.game_view.remove_custom(index)?;
        self.publish_snapshot();
        Ok(())
    }
}
