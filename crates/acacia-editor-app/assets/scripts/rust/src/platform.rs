use acacia_core::Resource;

pub enum PlatformRequest {
    ExportTrace,
}

#[derive(Default)]
pub struct EditorPlatform {
    pub requests: Vec<PlatformRequest>,
    pub dialog_open: bool,
}

impl Resource for EditorPlatform {}
