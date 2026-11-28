//! The play child on a controlled 1/60-second clock: every step Play takes
//! advances the game by exactly one sixtieth of a second, whatever the wall
//! clock did, so a Play session paused at entry and stepped frame by frame
//! shows the frames a player on the same clock renders. The project frame
//! comparison (`gpu.project-frames`) plays through it.

use std::process::ExitCode;

use acacia_editor_runtime::{ControlledClock, RuntimePlayBackend};

fn main() -> ExitCode {
    // SAFETY: the first statement of `main`, before any thread starts.
    unsafe { acacia_editor_runtime::enable_modifiable_assemblies() };
    let mut backend = RuntimePlayBackend::new(acacia_play_child::package_editors::LINKED_PACKAGES);
    let clock = ControlledClock {
        frame_delta_secs: 1.0 / 60.0,
        fixed_delta_secs: None,
    };
    if let Err(error) = backend.set_controlled_clock(clock) {
        eprintln!("controlled-play-child: {error}");
        return ExitCode::FAILURE;
    }
    acacia_play_child::run(std::env::args_os().skip(1), &mut backend)
}
