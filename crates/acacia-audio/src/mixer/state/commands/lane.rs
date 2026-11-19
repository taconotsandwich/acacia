use super::*;

mod mix;
mod output;
mod reflect;
mod spatial;

impl MixerEngine {
    pub(super) fn apply_lane_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::Mix(command) => self.apply_mix_lane(command),
            AudioCommand::Spatial(command) => self.apply_spatial_lane(command),
            AudioCommand::Reflect(command) => self.apply_reflect_lane(command),
            AudioCommand::Output(command) => self.apply_output_lane(command),
            _ => unreachable!("lane command dispatch"),
        }
    }
}
