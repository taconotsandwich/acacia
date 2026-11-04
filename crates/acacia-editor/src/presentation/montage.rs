use crate::montage_authoring::{MontageEditorSnapshot, MontagePreviewSnapshot};

pub fn stamp(view: &MontageEditorSnapshot) -> String {
    format!("{}:{}:{}", view.asset_id, view.source_sha256, view.revision)
}

pub fn preview_status(preview: &MontagePreviewSnapshot) -> String {
    match &preview.pose {
        Ok(_) => format!(
            "{:.3} / {:.3} s. Rest pose: blue. Montage: orange.",
            preview.time, preview.duration
        ),
        Err(error) => error.clone(),
    }
}
