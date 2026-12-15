//! Schedule-driven systems plus their `&mut World` "exclusive" variants used
//! by `App::physics_2d_simulate`.

pub mod character;
pub mod cleanup;
pub mod joints;
pub mod publish;
pub mod step;
pub mod sync;
pub mod writeback;

pub use character::{CharacterMotionBuffer2D, character_clear_deactivated_2d, character_move_2d};
pub use cleanup::physics_cleanup_2d;
pub use joints::{joint_break_check_2d, joint_sync_2d};
pub use publish::physics_publish_events_2d;
pub use step::physics_step_2d;
pub use sync::{PhysicsSyncScratch2D, physics_sync_2d};
pub use writeback::{cache_parent_transforms_2d, physics_writeback_2d};
