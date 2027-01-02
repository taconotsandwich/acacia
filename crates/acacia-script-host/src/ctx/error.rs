//! Why the host refused a structural or application call of a script.

use acacia_scripting_core::StatusCode;

/// Why an [`Application`](super::Application) call was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ApplicationError {
    /// The host exposes no service for the call.
    #[error("the host has no application service for the call")]
    Unavailable,
}

/// Why a node was not spawned or created.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum SpawnError {
    /// The host has no node stack to spawn with.
    #[error("the host cannot spawn nodes")]
    Unavailable,
    /// The node asset has not finished loading.
    #[error("the node asset is not loaded")]
    NotLoaded,
    /// The node asset failed to load, or the handle names no node asset.
    #[error("the handle holds no usable node asset")]
    InvalidAsset,
    /// The asset, the placement or the parent cannot be used for a node.
    #[error("the asset, the placement or the parent cannot be used for a node")]
    InvalidPlacement,
    /// The parent is not alive.
    #[error("the parent is not alive")]
    ParentDead,
    /// The placement or the parent is of another dimension than the node.
    #[error("the placement or the parent is of another dimension than the node")]
    DimensionMismatch,
    /// The node name is empty or blank.
    #[error("the node name is empty")]
    InvalidName,
    /// The call was made outside a script callback.
    #[error("nodes are spawned only inside a script callback")]
    OutsideCallback,
}

impl SpawnError {
    /// Why the host answered `status`, which is not `Ok`.
    pub(super) fn of_status(status: StatusCode) -> Self {
        match status {
            StatusCode::NotReady => Self::NotLoaded,
            StatusCode::InvalidHandle => Self::InvalidAsset,
            StatusCode::EntityDead => Self::ParentDead,
            StatusCode::DimensionMismatch => Self::DimensionMismatch,
            StatusCode::InternalError => Self::Unavailable,
            _ => Self::InvalidPlacement,
        }
    }
}

/// Why a teleport was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TeleportError {
    /// The host runs without the package of the pose's dimension.
    #[error("the host has no package for the dimension of the pose")]
    DimensionMismatch,
}

impl TeleportError {
    /// What the host's answer `status` to a teleport means.
    pub(super) fn check(status: StatusCode) -> Result<(), Self> {
        match status {
            StatusCode::Ok => Ok(()),
            _ => Err(Self::DimensionMismatch),
        }
    }
}
