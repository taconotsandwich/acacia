mod motion;
pub use motion::acacia_character_controller3d_move;

mod read;
pub use read::{
    acacia_character_controller3d_get_ground_normal, acacia_character_controller3d_get_is_grounded,
    acacia_character_controller3d_get_velocity,
};

mod settings;
pub use settings::{
    acacia_character_controller3d_set_skin_width, acacia_character_controller3d_set_slope_limit,
    acacia_character_controller3d_set_step_height,
};

#[cfg(test)]
mod tests;
