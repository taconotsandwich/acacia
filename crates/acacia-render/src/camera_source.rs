/// The authored camera component family a camera comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CameraSourceKind {
    Camera3D,
    Camera2D,
}
