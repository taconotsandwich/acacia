use std::sync::Arc;

use acacia_gpu::api::{CommandEncoderDescriptor, ComputePassDescriptor, ShaderArtifactPackage, ShaderEntryPoint};
use acacia_rhi::{
    ArtifactFormatId, BufferDescriptor, BufferUsages, ComputeCommand, ShaderArtifact, ShaderDescriptor,
    ShaderEntryPointId, ShaderStage,
};

use super::*;
use crate::timestamp_test_support::Fixture;

/// A library holding a `cs_step` package for `gpu`'s backend under
/// [`KEYED_SORT_SHADER`].
fn library(gpu: &GpuDevice) -> ShaderLibrary {
    let package = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [1; 32],
            artifact_digest: [1; 32],
            interface_digest: [1; 32],
            artifact: ShaderArtifact {
                backend: gpu.backend().id,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: Arc::from([]),
                backend_abi: Arc::from([]),
            },
        }],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: "cs_step".to_string(),
            id: ShaderEntryPointId::new(1, 1).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap();
    ShaderLibrary::from_packages([(VariantKey::new(KEYED_SORT_SHADER, BTreeSet::new()), package)]).unwrap()
}

/// One pass of `cs_step` over `entries` on the CPU, as the kernel runs it.
fn run_pass(entries: &mut [u32], pass: KeyedSortPass) {
    let [j, k, count, words] = pass.info;
    let stride = (words + 1) as usize;
    for i in 0..count {
        let partner = i ^ j;
        if partner <= i {
            continue;
        }
        let (a, b) = (i as usize * stride, partner as usize * stride);
        let ascending = (i & k) == 0;
        if (entries[b..b + stride] < entries[a..a + stride]) == ascending {
            for word in 0..stride {
                entries.swap(a + word, b + word);
            }
        }
    }
}

#[test]
fn the_entry_count_rounds_up_to_a_power_of_two() {
    assert_eq!(KeyedSortLayout::new(0, 1).count(), 1);
    assert_eq!(KeyedSortLayout::new(1, 1).count(), 1);
    assert_eq!(KeyedSortLayout::new(5, 2).count(), 8);
    assert_eq!(KeyedSortLayout::new(16, 4).count(), 16);
}

#[test]
fn an_entry_holds_its_key_words_and_its_index() {
    let layout = KeyedSortLayout::new(5, 3);
    assert_eq!(layout.words(), 3);
    assert_eq!(layout.entry_bytes(), 16);
    assert_eq!(layout.bytes(), 8 * 16);
}

#[test]
#[should_panic(expected = "1 to 4 words")]
fn a_key_of_no_words_is_refused() {
    KeyedSortLayout::new(4, 0);
}

#[test]
#[should_panic(expected = "1 to 4 words")]
fn a_key_of_five_words_is_refused() {
    KeyedSortLayout::new(4, 5);
}

/// The network over `count` entries runs `log2(count) * (log2(count) + 1) / 2`
/// passes; one entry needs none.
#[test]
fn the_network_runs_every_bitonic_pass_in_order() {
    assert!(KeyedSortLayout::new(1, 1).passes().is_empty());
    let passes: Vec<[u32; 2]> = KeyedSortLayout::new(8, 2)
        .passes()
        .into_iter()
        .map(|pass| {
            assert_eq!(pass.info[2..], [8, 2]);
            [pass.info[0], pass.info[1]]
        })
        .collect();
    assert_eq!(passes, [[1, 2], [2, 4], [1, 4], [4, 8], [2, 8], [1, 8]]);
    assert_eq!(KeyedSortLayout::new(1 << 10, 1).passes().len(), 55);
}

/// The passes sort entries by their key words, most significant first, and
/// break ties on the index; padding sorts last.
#[test]
fn the_passes_sort_entries_lexicographically_with_the_index_last() {
    for words in 1..=MAX_KEY_WORDS {
        let layout = KeyedSortLayout::new(37, words);
        let stride = words as usize + 1;
        let mut state = 0x2545_f491_u32;
        let mut entries = vec![SORT_PADDING; layout.count() as usize * stride];
        for index in 0..37u32 {
            let entry = &mut entries[index as usize * stride..][..stride];
            for word in &mut entry[..words as usize] {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                // Few distinct values, so keys tie and the index decides.
                *word = state % 3;
            }
            entry[words as usize] = index;
        }
        let expected = {
            let mut sorted: Vec<&[u32]> = entries.chunks(stride).collect();
            sorted.sort();
            sorted.concat()
        };
        for pass in layout.passes() {
            run_pass(&mut entries, pass);
        }
        assert_eq!(entries, expected, "{words} key words");
    }
}

/// Each pass binds the passes uniform at its own offset and dispatches one
/// thread per entry, in the order the offsets are given.
#[test]
fn the_sort_dispatches_each_pass_at_its_offset() {
    let fixture = Fixture::with_resources();
    let gpu = fixture.gpu.clone().with_pipeline_waiting(true);
    let sort = KeyedSort::new(&gpu, &library(&gpu)).unwrap();
    let layout = KeyedSortLayout::new(100, 2);
    let passes = gpu
        .create_buffer(&BufferDescriptor::labeled("passes", 256 * 2, BufferUsages::UNIFORM))
        .unwrap();
    let entries = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "entries",
            layout.bytes(),
            BufferUsages::STORAGE,
        ))
        .unwrap();
    let group = sort
        .bind_group(&gpu, &passes, &entries, acacia_rhi::BindGroupLifetime::Transient)
        .unwrap();

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor { label: None });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: None,
            timestamp_writes: None,
        });
        sort.encode(&mut pass, &group, layout, &[0, 256]);
    }
    gpu.submit(encoder.finish()).unwrap();

    let commands = std::mem::take(&mut fixture.raw.state().compute);
    let [ComputeCommand::SetPipeline(_), rest @ ..] = commands.as_slice() else {
        panic!("the sort sets its pipeline first: {commands:?}");
    };
    let recorded: Vec<(u32, Vec<u32>)> = rest
        .chunks(2)
        .map(|pair| match pair {
            [
                ComputeCommand::SetBindGroup {
                    index, dynamic_offsets, ..
                },
                ComputeCommand::DispatchWorkgroups(workgroups),
            ] => {
                assert_eq!(*workgroups, [2, 1, 1], "128 entries in workgroups of 64");
                (*index, dynamic_offsets.clone())
            }
            other => panic!("a pass binds its group and dispatches: {other:?}"),
        })
        .collect();
    assert_eq!(recorded, [(0, vec![0]), (0, vec![256])]);
}
