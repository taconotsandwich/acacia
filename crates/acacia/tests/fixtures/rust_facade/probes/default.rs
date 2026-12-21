use acacia::{
    input::Input, rendering3d::Camera3D, window::WindowId,
};

fn main() {
    let _ = std::any::TypeId::of::<Input>();
    let _ = std::any::TypeId::of::<Camera3D>();
    let _ = std::any::TypeId::of::<WindowId>();
}
