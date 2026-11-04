use acacia_app::App;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod rooms;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(super) use rooms::install_rooms;

pub(super) fn install_spatial(_app: &mut App) {}
