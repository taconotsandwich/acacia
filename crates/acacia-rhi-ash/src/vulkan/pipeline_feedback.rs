use acacia_rhi::{ComputePipelineDescriptor, RenderPipelineDescriptor, ShaderHandle};
use ash::vk;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

pub(super) fn record_render(
    descriptor: &RenderPipelineDescriptor,
    feedback: &vk::PipelineCreationFeedback,
) {
    record(feedback, || {
        let label = descriptor.label.as_deref().unwrap_or_default();
        let mut key = descriptor.clone();
        key.label = None;
        key.bind_group_layouts.clear();
        key.vertex.shader = ShaderHandle::PLACEHOLDER;
        if let Some(fragment) = &mut key.fragment {
            fragment.shader = ShaderHandle::PLACEHOLDER;
        }
        format!("{label}: {key:?}")
    });
}

pub(super) fn record_compute(
    descriptor: &ComputePipelineDescriptor,
    feedback: &vk::PipelineCreationFeedback,
) {
    record(feedback, || {
        let label = descriptor.label.as_deref().unwrap_or_default();
        let mut key = descriptor.clone();
        key.label = None;
        key.bind_group_layouts.clear();
        key.shader = ShaderHandle::PLACEHOLDER;
        format!("{label}: {key:?}")
    });
}

fn record(feedback: &vk::PipelineCreationFeedback, describe: impl FnOnce() -> String) {
    static OUTPUT: OnceLock<Option<Mutex<File>>> = OnceLock::new();
    let output = OUTPUT.get_or_init(|| {
        let path = std::env::var_os("ACACIA_PIPELINE_PROFILE")?;
        match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(file) => Some(Mutex::new(file)),
            Err(error) => {
                eprintln!("pipeline profile {:?}: {error}", path);
                None
            }
        }
    });
    if let Some(output) = output {
        let label = describe().replace('"', "\"\"");
        let valid = feedback
            .flags
            .contains(vk::PipelineCreationFeedbackFlags::VALID);
        let hit = feedback
            .flags
            .contains(vk::PipelineCreationFeedbackFlags::APPLICATION_PIPELINE_CACHE_HIT);
        let row = format!("\"{label}\",{},{valid},{hit}\n", feedback.duration);
        let _ = output
            .lock()
            .expect("pipeline profile poisoned")
            .write_all(row.as_bytes());
    }
}
