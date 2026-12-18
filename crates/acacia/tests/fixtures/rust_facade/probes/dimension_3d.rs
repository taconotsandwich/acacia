use acacia::{
    ecs::Transform3D, physics3d::Rigidbody3D, rendering::CameraViewport, rendering3d::Camera3D,
};

fn main() {
    let _ = std::any::TypeId::of::<Transform3D>();
    let _ = std::any::TypeId::of::<Rigidbody3D>();
    let _ = std::any::TypeId::of::<CameraViewport>();
    let _ = std::any::TypeId::of::<Camera3D>();
}
