// A game generates its typed controls through the facade alone.
use acacia::input::{InputAction, InputActionMap, controls};

#[controls("PlayerControls.acaciadata")]
struct PlayerControls;

fn main() {
    let jump: InputAction<bool> = PlayerControls::GAMEPLAY.jump;
    let steer: InputAction<f32> = PlayerControls::GAMEPLAY.steer;
    let map: InputActionMap = player_controls::Gameplay::MAP;
    let frame = std::mem::size_of::<player_controls::GameplayFrame>();
    println!("{} {} {} {}", jump.path(), steer.path(), map.name(), frame > 0);
}
