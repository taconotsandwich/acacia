/// FFI-safe contact point matching the layout expected by the managed runtime.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiContactPoint {
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub normal_z: f32,
    pub penetration: f32,
    pub impulse: f32,
}

mod dispatch;
pub use dispatch::{dispatch_collision_events, dispatch_trigger_events};

mod registration;
pub use registration::{
    acacia_script_register_collision_callback, acacia_script_register_trigger_callback,
};

#[cfg(test)]
mod tests;
