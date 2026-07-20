use acacia_editor_protocol::EditorHostValue;

use super::object;

pub(crate) fn render_frame_value(frame: &crate::play::RenderedFrame) -> EditorHostValue {
    object([
        ("path", frame.path.display().to_string().into()),
        ("width", (frame.width as u64).into()),
        ("height", (frame.height as u64).into()),
        ("nonBlank", frame.non_blank.into()),
        ("meanLuma", EditorHostValue::F64(frame.mean_luma as f64)),
    ])
}
