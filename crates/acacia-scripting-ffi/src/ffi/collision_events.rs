/// FFI-safe 3D contact point matching the layout expected by the managed runtime.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiContactPoint3D {
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub normal_z: f32,
    pub penetration: f32,
    pub impulse: f32,
}

/// FFI-safe 2D contact point matching the layout expected by the managed runtime.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiContactPoint2D {
    pub position_x: f32,
    pub position_y: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub penetration: f32,
    pub impulse: f32,
}

mod dispatch;
pub use dispatch::{
    dispatch_collision_events_2d, dispatch_collision_events_3d, dispatch_trigger_events_2d,
    dispatch_trigger_events_3d,
};

mod registration;
pub use registration::{
    acacia_script_register_collision_callback_2d, acacia_script_register_collision_callback_3d,
    acacia_script_register_trigger_callback_2d, acacia_script_register_trigger_callback_3d,
};

#[cfg(test)]
mod tests;
