use acacia::{physics2d::Rigidbody2D, render::RenderGraph, render2d::Camera2D};

fn main() {
    let _ = std::any::TypeId::of::<Rigidbody2D>();
    let _ = std::any::TypeId::of::<RenderGraph>();
    let _ = std::any::TypeId::of::<Camera2D>();
}
