use super::*;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_mixer::MidiQueueOptions;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::atomic::{AtomicBool, Ordering};

struct QuietSink(Arc<AtomicBool>);

impl crate::midi::backend::Output for QuietSink {
    fn send(&mut self, _: &[u8]) -> Result<(), AudioError> {
        Ok(())
    }
}

impl Drop for QuietSink {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn output_budget_refusal_precedes_connection_and_cleans_partial_preparation() {
    let audio = audio();
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let options = MidiQueueOptions {
        capacity: 1,
        max_bytes: 3,
    };
    for allowance in [
        0,
        acacia_audio_core::memory::arc_storage_bytes::<Shared>() as u64 - 1,
    ] {
        memory.set_limit(None, baseline + allowance).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                MidiOutput::connect(&audio, options, || {
                    panic!("a refused output must not open its backend")
                }),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
    }
    memory.set_limit(None, u64::MAX).unwrap();
    let failure = MidiOutput::connect(&audio, options, || {
        Err(AudioError::InvalidParameter {
            name: "test output",
            reason: "unavailable",
        })
    });
    assert!(matches!(failure, Err(AudioError::InvalidParameter { .. })));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);

    let closed = Arc::new(AtomicBool::new(false));
    let sink: crate::midi::backend::OutputSink = Box::new(QuietSink(Arc::clone(&closed)));
    let mut info = port();
    info.name.reserve(1024);
    let failure = MidiOutput::connect(&audio, options, || {
        memory
            .set_limit(None, memory.usage(None).reserved_bytes)
            .unwrap();
        Ok((info, sink))
    });
    assert!(matches!(failure, Err(AudioError::MemoryBudget { .. })));
    assert!(closed.load(Ordering::Acquire));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn output_memory_follows_worker_connection_port_and_shared_status_lifetimes() {
    let audio = audio();
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let closed = Arc::new(AtomicBool::new(false));
    let mut info = port();
    info.name.reserve(1024);
    let text_bytes = (info.name.capacity() + info.id.capacity()) as u64;
    let mut output = MidiOutput::connect(&audio, Default::default(), || {
        Ok((info, Box::new(QuietSink(Arc::clone(&closed)))))
    })
    .unwrap();
    let running = memory.usage(None).reserved_bytes;
    assert!(
        running
            > baseline
                + text_bytes
                + acacia_audio_core::memory::arc_storage_bytes::<Shared>() as u64
    );
    let status = Arc::clone(&output.shared);
    output.close();
    assert!(closed.load(Ordering::Acquire));
    assert!(output.status().closed);
    assert_eq!(output.port().name, "Test output");
    let stopped = memory.usage(None).reserved_bytes;
    assert!(stopped < running);
    drop(output);
    assert_eq!(memory.usage(None).reserved_bytes, stopped - text_bytes);
    assert!(status.lock().closed);
    drop(status);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Samples))
            .reserved_bytes,
        0
    );
}
