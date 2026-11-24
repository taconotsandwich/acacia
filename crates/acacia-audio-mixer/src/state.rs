use crate::AudioCommand;
use crate::transport::RuntimeSender;
use crossbeam_channel::Sender;
pub mod command_sink;
pub mod options;
pub mod prepared_layout;
#[derive(Debug)]
pub struct RuntimeAudioCommand {
    pub generation: u64,
    pub command: AudioCommand,
}

#[derive(Clone)]
pub enum AudioCommandSender {
    Direct(Sender<AudioCommand>),
    Runtime(RuntimeSender),
}

mod format;
pub use format::{validate_clip, validate_render_format};
