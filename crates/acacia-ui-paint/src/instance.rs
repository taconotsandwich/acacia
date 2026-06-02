#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiRectInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub corner_radius: f32,
    pub _padding: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiTextInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct UiImageInstance {
    pub key: String,
    pub instance: UiTextInstance,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiShadowInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub color: [f32; 4],
    pub corner_radius: f32,
    pub blur_radius: f32,
    pub inset: f32, // 0.0 = outset, 1.0 = inset
    pub _padding: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn rect_instance_size() {
        assert_eq!(std::mem::size_of::<UiRectInstance>(), 48);
    }

    #[test]
    fn text_instance_size() {
        assert_eq!(std::mem::size_of::<UiTextInstance>(), 48);
    }

    #[test]
    fn rect_instance_zeroed() {
        let inst = UiRectInstance::zeroed();
        assert_eq!(inst.position, [0.0, 0.0]);
        assert_eq!(inst.size, [0.0, 0.0]);
        assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(inst.corner_radius, 0.0);
    }

    #[test]
    fn shadow_instance_size() {
        assert_eq!(std::mem::size_of::<UiShadowInstance>(), 48);
    }

    #[test]
    fn shadow_instance_zeroed() {
        let inst = UiShadowInstance::zeroed();
        assert_eq!(inst.position, [0.0, 0.0]);
        assert_eq!(inst.size, [0.0, 0.0]);
        assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(inst.corner_radius, 0.0);
        assert_eq!(inst.blur_radius, 0.0);
        assert_eq!(inst.inset, 0.0);
    }

    #[test]
    fn text_instance_zeroed() {
        let inst = UiTextInstance::zeroed();
        assert_eq!(inst.position, [0.0, 0.0]);
        assert_eq!(inst.uv_min, [0.0, 0.0]);
        assert_eq!(inst.uv_max, [0.0, 0.0]);
        assert_eq!(inst.color, [0.0, 0.0, 0.0, 0.0]);
    }
}
