use super::*;
use crate::AudioCommand;

#[test]
fn a_suspended_producer_cannot_block_the_consumer() {
    let (sender, mut receiver) = runtime_channel(1);
    sender
        .try_send(RuntimeAudioCommand {
            generation: 1,
            command: AudioCommand::SetMasterVolume { volume: 0.25 },
        })
        .unwrap();
    let producer = sender.0.lock().unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            receiver.pop().unwrap().command,
            AudioCommand::SetMasterVolume { volume: 0.25 }
        ));
        assert!(receiver.pop().is_err());
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(
        sender
            .try_send(RuntimeAudioCommand {
                generation: 1,
                command: AudioCommand::SetMasterVolume { volume: 0.5 }
            })
            .is_err()
    );
    drop(producer);
    sender
        .try_send(RuntimeAudioCommand {
            generation: 1,
            command: AudioCommand::SetMasterVolume { volume: 0.5 },
        })
        .unwrap();
}
