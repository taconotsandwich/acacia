use super::*;

#[repr(C)]
struct TestBuffers<const N: usize> {
    count: u32,
    buffers: [AudioBuffer; N],
}

fn buffers<const N: usize>(channels: [&mut [f32]; N], frames: usize) -> TestBuffers<N> {
    TestBuffers {
        count: N as u32,
        buffers: channels.map(|samples| AudioBuffer {
            mNumberChannels: 1,
            mDataByteSize: (frames * size_of::<f32>()) as u32,
            mData: samples.as_mut_ptr().cast(),
        }),
    }
}

#[test]
fn variable_callbacks_preserve_channel_order_and_buffer_boundaries() {
    check_channels::<1>();
    check_channels::<2>();
    check_channels::<4>();
    check_channels::<6>();
    check_channels::<8>();
    check_channels::<12>();
}

fn check_channels<const N: usize>() {
    let mut adapter = PlanarBuffer::new(N as u16, 256, &AudioMemory::default()).unwrap();
    let mut clock = 0usize;
    for frames in [0, 1, 255, 256, 257, 1025, 3079] {
        let mut samples: [Vec<f32>; N] = std::array::from_fn(|_| vec![12345.0; frames + 8]);
        let mut output = buffers(samples.each_mut().map(Vec::as_mut_slice), frames);
        let start = clock;
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                // SAFETY: `output` is a complete list over live channel storage.
                let missing = unsafe {
                    adapter.output(NonNull::from(&mut output).cast(), frames as u32, |pcm| {
                        for frame in pcm.as_chunks_mut::<N>().0 {
                            for (channel, sample) in frame.iter_mut().enumerate() {
                                *sample = (clock * 100 + channel) as f32;
                            }
                            clock += 1;
                        }
                        0
                    })
                }
                .unwrap();
                assert_eq!(missing, 0);
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(clock, start + frames);
        for (channel, samples) in samples.iter().enumerate() {
            for (frame, &sample) in samples[..frames].iter().enumerate() {
                assert_eq!(sample, ((start + frame) * 100 + channel) as f32);
            }
            assert_eq!(&samples[frames..], &[12345.0; 8]);
        }
    }
}

#[test]
fn malformed_output_is_rejected_before_consuming_pcm() {
    let mut adapter = PlanarBuffer::new(2, 256, &AudioMemory::default()).unwrap();
    let mut left = [5.0; 256];
    let mut right = [6.0; 256];
    for invalid in 0..3 {
        let mut output = buffers([&mut left[..], &mut right[..]], 256);
        match invalid {
            0 => output.count = 1,
            1 => output.buffers[1].mDataByteSize = 1020,
            _ => output.buffers[1].mNumberChannels = 2,
        }
        // SAFETY: `output` is a complete list over live channel storage.
        let result = unsafe {
            adapter.output(NonNull::from(&mut output).cast(), 256, |_| {
                panic!("invalid PHASE output must not advance the mixer");
            })
        };
        assert_eq!(result, Err(()));
        assert_eq!(left, [5.0; 256]);
        assert_eq!(right, [6.0; 256]);
    }
}

#[test]
fn phase_buffer_admission_precedes_allocation_and_follows_storage_lifetime() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let bytes = (12 * 256 * size_of::<f32>()) as u64;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(PlanarBuffer::new(12, 256, &memory),
            Err(AudioError::MemoryBudget { requested, available: 0, .. }) if requested == bytes));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let buffer = PlanarBuffer::new(12, 256, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert!(matches!(
        PlanarBuffer::new(1, 1, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    drop(buffer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn phase_buffer_invalid_capacity_refuses_without_allocation() {
    let memory = AudioMemory::default();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for (channels, frames) in [
            (0, 256),
            (65, 256),
            (2, 0),
            (2, usize::MAX),
            (1, isize::MAX as usize),
        ] {
            assert!(matches!(
                PlanarBuffer::new(channels, frames, &memory),
                Err(AudioError::InvalidParameter {
                    name: "PHASE conversion capacity",
                    ..
                })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
