use acacia::{physics3d::Rigidbody3D, render::RenderGraph, render3d::Camera3D};

fn main() {
    let _ = std::any::TypeId::of::<Rigidbody3D>();
    let _ = std::any::TypeId::of::<RenderGraph>();
    let _ = std::any::TypeId::of::<Camera3D>();
}
