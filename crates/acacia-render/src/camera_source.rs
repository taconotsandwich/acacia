/// The authored camera component family a camera comes from. A renderer asset
/// is authored for one of them. New families are added as variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum CameraSourceKind {
    Camera3D,
    Camera2D,
}
