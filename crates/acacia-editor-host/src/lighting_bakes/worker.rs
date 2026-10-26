use super::input::Input;
use acacia_light3d::ReflectionProbeData;
use std::sync::mpsc;
use std::thread::JoinHandle;
use uuid::Uuid;

pub(super) enum Failure {
    Cancelled,
    Failed(String),
}

pub(super) fn publish(
    input: Input,
    probes: Vec<(Uuid, ReflectionProbeData)>,
) -> (JoinHandle<()>, mpsc::Receiver<Result<usize, String>>) {
    let (sender, receiver) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if !input.source_unchanged() {
                return Err("The saved world changed before publication.".into());
            }
            let count = probes.len();
            for (node, data) in probes {
                let source = data.to_source().map_err(|error| error.to_string())?;
                let path = ReflectionProbeData::baked_path(&input.scene, node);
                std::fs::write(path, source)
                    .map_err(|error| format!("Reflection source publication failed: {error}"))?;
            }
            Ok(count)
        }))
        .unwrap_or_else(|_| Err("The lighting publication worker panicked.".into()));
        let _ = sender.send(result);
    });
    (thread, receiver)
}
