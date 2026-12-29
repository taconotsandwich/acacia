//! GPU execution contracts for `acacia-render`'s shared keyed sort: the
//! device sorts like the CPU sorts the same entries. The keys are integers,
//! so the orders match exactly.

use acacia_gpu::GpuDevice;
use acacia_gpu::api::{BufferInitDescriptor, CommandEncoderDescriptor, ComputePassDescriptor};
use acacia_render::keyed_sort::{KeyedSort, KeyedSortLayout, MAX_KEY_WORDS, SORT_PADDING};
use acacia_rhi::BufferUsages;
use acacia_shader_aot::build_shader_library;
use acacia_shader_test_support::shader_backend;

/// `live` entries of `words` key words in a sort of `capacity`, padded to its
/// count. Keys take few distinct values, the largest among them, so equal
/// keys and keys as large as the padding's are common; indices run backwards
/// so the input order is not already the tie-break's.
fn entries(layout: KeyedSortLayout, live: u32, seed: u32) -> Vec<u32> {
    let stride = layout.words() as usize + 1;
    let mut state = seed;
    let mut entries = vec![SORT_PADDING; layout.count() as usize * stride];
    for (index, entry) in entries.chunks_mut(stride).take(live as usize).enumerate() {
        for word in &mut entry[..stride - 1] {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *word = [0, 1, 7, u32::MAX][(state % 4) as usize];
        }
        entry[stride - 1] = live - 1 - index as u32;
    }
    entries
}

/// Sorts `entries` on `gpu` and reads them back.
fn sort_on_device(gpu: &GpuDevice, sort: &KeyedSort, layout: KeyedSortLayout, entries: &[u32]) -> Vec<u32> {
    let stride = gpu.min_uniform_buffer_offset_alignment().max(16) as usize;
    let passes = layout.passes();
    let mut uniforms = vec![0u8; passes.len().max(1) * stride];
    for (index, pass) in passes.iter().enumerate() {
        uniforms[index * stride..][..16].copy_from_slice(bytemuck::bytes_of(pass));
    }
    let offsets: Vec<u32> = (0..passes.len()).map(|index| (index * stride) as u32).collect();
    let uniforms = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("keyed_sort_passes"),
            contents: &uniforms,
            usage: BufferUsages::UNIFORM,
        })
        .unwrap();
    let buffer = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("keyed_sort_entries"),
            contents: bytemuck::cast_slice(entries),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        })
        .unwrap();
    let group = sort
        .bind_group(gpu, &uniforms, &buffer, acacia_rhi::BindGroupLifetime::Transient)
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("keyed_sort"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("keyed_sort"),
            timestamp_writes: None,
        });
        sort.encode(&mut pass, &group, layout, &offsets);
    }
    let submission = gpu.submit(encoder.finish()).unwrap();
    let bytes = pollster::block_on(gpu.read_buffer(&buffer, 0..layout.bytes(), Some(submission))).unwrap();
    let (words, _) = bytes.as_chunks::<4>();
    words.iter().map(|word| u32::from_le_bytes(*word)).collect()
}

/// Every key width sorts lexicographically, with the index breaking ties
/// and the padding last, over counts that span one and several workgroups.
#[test]
fn the_device_sorts_like_the_cpu_for_every_key_width() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = build_shader_library(
        &[("acacia-render", &[acacia_render::shader_registry::KEYED_SORT_VARIANTS])],
        &[shader_backend(&gpu)],
    )
    .unwrap();
    let sort = KeyedSort::new(&gpu, &shaders).unwrap();
    for words in 1..=MAX_KEY_WORDS {
        for (capacity, live) in [(1, 1), (5, 3), (37, 37), (300, 211)] {
            let layout = KeyedSortLayout::new(capacity, words);
            let input = entries(layout, live, 0x9e37_79b9 ^ words ^ capacity);
            let stride = words as usize + 1;
            let mut expected: Vec<&[u32]> = input.chunks(stride).collect();
            expected.sort();
            let actual = sort_on_device(&gpu, &sort, layout, &input);
            assert_eq!(
                actual,
                expected.concat(),
                "{words} key words, {live} of {capacity} entries"
            );
        }
    }
}
