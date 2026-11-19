//! The sprite clip preview as the Animation Inspector reads and drives it: the same
//! reading as a graph preview, of the one animator the clip plays on.

use crate::session::{EditorSession, PreviewOwnerId};

use super::inspection::{
    AnimationInspection, AnimationInspectionError, AnimationInspectionSource, InspectedSprite,
};
use super::sprite_preview::SpriteClipPreview;

impl EditorSession {
    pub(super) fn sprite_preview_owner(&self) -> Option<PreviewOwnerId> {
        self.preview::<SpriteClipPreview>().map(|(owner, _)| owner)
    }

    /// A reading of the open sprite clip preview. It follows the clip's edits, so
    /// unlike a graph preview it has no older revision to refuse.
    pub(super) fn inspect_sprite_preview(
        &self,
        owner: PreviewOwnerId,
    ) -> Result<AnimationInspection, AnimationInspectionError> {
        let (_, preview) = self
            .preview::<SpriteClipPreview>()
            .ok_or(AnimationInspectionError::NoPreview)?;
        let player = preview.player.get();
        Ok(AnimationInspection {
            source: AnimationInspectionSource::Preview(owner),
            frame: player.frame(),
            animators: Vec::new(),
            sprites: vec![InspectedSprite {
                entity: player.entity(),
                playbacks: player.rows(),
            }],
            history: player.history(),
        })
    }

    /// End what the sprite clip preview plays. Returns whether one is open.
    pub(super) fn interrupt_sprite_preview(&mut self) -> bool {
        let Some((_, preview)) = self.preview_mut::<SpriteClipPreview>() else {
            return false;
        };
        preview.player.get_mut().interrupt();
        true
    }
}
