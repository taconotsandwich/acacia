use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AudioCommandCaptureOptions {
    pub max_checkpoint_bytes: usize,
    pub max_input_bytes: usize,
    pub max_commands: usize,
    pub max_payload_bytes: usize,
    pub max_render_blocks: usize,
}

impl Default for AudioCommandCaptureOptions {
    fn default() -> Self {
        Self {
            max_checkpoint_bytes: 16 * 1024 * 1024,
            max_input_bytes: 16 * 1024 * 1024,
            max_commands: 4096,
            max_payload_bytes: 16 * 1024 * 1024,
            max_render_blocks: 65536,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCommandDisposition {
    Queued,
    Dispatched,
    Rejected,
    Discarded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioCommandApplication {
    pub mixer: u64,
    pub order: u64,
    pub render_block: u64,
    pub render_frame: u64,
    pub dsp_sample: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCheckpointStatus {
    #[default]
    Pending,
    Ready,
    Unavailable,
    CapacityExceeded,
    Discarded,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AudioCommandCaptureStatus {
    pub checkpoint: AudioCheckpointStatus,
    pub checkpoint_bytes: usize,
    pub input_bytes: usize,
    pub missed_input_observations: usize,
    pub pending_input_observations: bool,
    pub recording: bool,
    pub accepted_commands: u64,
    pub missed_commands: u64,
    pub accepted_graph_inputs: u64,
    pub missed_graph_inputs: u64,
    pub queued_graph_inputs: usize,
    pub applied_graph_inputs: usize,
    pub discarded_graph_inputs: usize,
    pub payload_bytes: usize,
    pub queued: usize,
    pub dispatched: usize,
    pub rejected: usize,
    pub discarded: usize,
    pub unavailable: usize,
    pub runtime_changed: bool,
    pub pending_render_blocks: usize,
    pub missed_render_blocks: usize,
}
