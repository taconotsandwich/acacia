use acacia::{
    ecs::Transform2D, physics2d::Rigidbody2D, rendering::CameraViewport, rendering2d::Camera2D,
};

fn main() {
    let _ = std::any::TypeId::of::<Transform2D>();
    let _ = std::any::TypeId::of::<Rigidbody2D>();
    let _ = std::any::TypeId::of::<CameraViewport>();
    let _ = std::any::TypeId::of::<Camera2D>();
}
