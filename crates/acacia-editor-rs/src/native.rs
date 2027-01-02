#[cfg(feature = "plugin")]
use acacia_core::engine::EntityBits;
use serde_json::Value;

mod dom_op;
mod window_state;
pub use dom_op::{EditorDomOp, EditorDrawItem, EditorElementImage, EditorTextUnit};
pub use window_state::{SavedWindow, SavedWindowError};

/// What a linked editor session asks of the editor that runs it.
/// Presentation carries typed DOM operations; editor requests keep the
/// common editor route envelope unchanged.
#[doc(hidden)]
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HostRequest {
    Editor {
        api: String,
        arguments: Value,
    },
    ClaimToken,
    Presentation {
        owner: GuiTarget,
        instance: u64,
        canvas: u64,
        operation: PresentationOperation,
    },
}

#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum GuiTarget {
    Window { id: String },
    Overlay { viewport: String, id: String },
    SettingsPage { path: String },
    Inspector { section: String },
}

/// One wire-encoded UI event forwarded from the host presentation proxy.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PresentationUIEvent {
    pub frame: u64,
    pub sequence: u64,
    pub wire: Vec<u8>,
}

#[cfg(feature = "plugin")]
impl PresentationUIEvent {
    /// Decode the canonical `[FfiUIEvent][tail]` bytes for a canvas entity
    /// encoded as raw bits.
    pub fn decode(&self, canvas_bits: u64) -> Result<acacia_ui_api::UIEvent, acacia_ui_api::UICodecError> {
        let canvas = acacia_core::Entity::new(canvas_bits as u32, (canvas_bits >> 32) as u32);
        acacia_ui_api::event_codec::decode_ui_event(&self.wire, Some(canvas), Some(self.frame), Some(self.sequence))
    }
}

#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PresentationOperation {
    DocumentInstance,
    Root,
    GetElement { element: u64 },
    GetElementById { id: String },
    ResolveState { name: String },
    Apply { op: EditorDomOp },
    TakeEvents,
}
