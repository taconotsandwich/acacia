#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonInspectionView {
    pub asset_id: String,
    pub asset_name: String,
    pub object_sha256: String,
    pub data: Result<SkeletonPoseView, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonPoseView {
    pub bones: Vec<SkeletonBoneView>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonBoneView {
    pub index: usize,
    pub parent: Option<usize>,
    /// Segments stay separate so names containing a slash remain unambiguous.
    pub path: Vec<String>,
    pub rest_translation: [f32; 3],
    pub rest_rotation: [f32; 4],
    pub rest_scale: [f32; 3],
    pub rest_model: [f32; 16],
    pub inverse_bind: [f32; 16],
    pub bind_model: [f32; 16],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkeletonPreviewMode {
    #[default]
    Rest,
    Bind,
    Overlay,
}

impl SkeletonPreviewMode {
    pub fn from_control(value: i32) -> Self {
        match value {
            1 => Self::Bind,
            2 => Self::Overlay,
            _ => Self::Rest,
        }
    }
}
