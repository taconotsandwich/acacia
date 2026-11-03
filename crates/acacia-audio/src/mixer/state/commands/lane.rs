use super::*;

mod container;
mod delivery;
mod mix;
mod music;
mod output;
mod reflect;
mod spatial;
mod sync;
mod synth;

impl MixerEngine {
    pub(super) fn apply_lane_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::Sync(command) => self.apply_sync_lane(command),
            AudioCommand::Container(command) => self.apply_container_lane(command),
            AudioCommand::Mix(command) => self.apply_mix_lane(command),
            AudioCommand::Spatial(command) => self.apply_spatial_lane(command),
            AudioCommand::Reflect(command) => self.apply_reflect_lane(command),
            AudioCommand::Music(command) => self.apply_music_lane(command),
            AudioCommand::Delivery(command) => self.apply_delivery_lane(command),
            AudioCommand::Output(command) => self.apply_output_lane(command),
            AudioCommand::Synth(command) => self.apply_synth_lane(command),
            _ => unreachable!("lane command dispatch"),
        }
    }
}
