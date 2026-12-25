pub struct TextureInfo {
    pub width: u32,
    pub height: u32,
    pub format: i32,
    pub mip_count: u32,
}

pub struct MeshInfo {
    pub vertex_count: usize,
    pub index_count: usize,
    pub bounds: [f32; 6],
}

pub struct AudioClipInfo {
    pub duration: f64,
    pub channels: u32,
    pub sample_rate: u32,
    pub load_type: i32,
}

pub struct MaterialInfo {
    pub base_color: acacia_core::Color,
    pub metallic: f32,
    pub roughness: f32,
}

pub struct DiffusionProfileInfo {
    pub values: [f32; 10],
}

pub struct AnimationClip3DInfo {
    pub duration: f32,
    pub sample_rate: f32,
    pub track_count: usize,
}
