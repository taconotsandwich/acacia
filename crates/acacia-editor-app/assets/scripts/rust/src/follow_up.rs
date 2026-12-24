use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::request_update_after;

/// The frame the shell asks for right after the one it runs, and why.
///
/// A host that draws on demand runs a frame for input or for a request. What
/// an update leaves for the next one to read -- a layout it asked for, an
/// answer it gave itself -- comes with neither, so the update asks for that
/// frame here and says what it waits for.
#[derive(Clone, Default)]
pub struct FollowUp {
    reasons: Vec<&'static str>,
}

impl FollowUp {
    /// Ask for the next frame at once, for `why`.
    pub fn request(&mut self, doc: &Document<'_>, why: &'static str) {
        request_update_after(doc, std::time::Duration::ZERO);
        if !self.reasons.contains(&why) {
            self.reasons.push(why);
        }
    }

    /// Why this update asked for the next frame, leaving nothing for the next.
    pub fn take(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.reasons)
    }
}
