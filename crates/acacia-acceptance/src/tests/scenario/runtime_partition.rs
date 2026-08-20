use std::path::PathBuf;

use acacia_node::{parse_node_file, read_node_file};

use super::*;

#[derive(Debug)]
struct PartitionObservation {
    scenario_root: PathBuf,
    final_frame: u64,
    frame_zero: RuntimeNodeFileProjection,
    frame_sixty: RuntimeNodeFileProjection,
}

#[test]
fn isolated_fixed_frame_partitions_have_bit_identical_complete_projections() {
    let contiguous = observe_partition(&[60]);
    let partitioned = observe_partition(&[30, 30]);

    assert_ne!(
        contiguous.scenario_root, partitioned.scenario_root,
        "the equivalent runs must use isolated scenario workspaces"
    );
    assert_eq!(contiguous.final_frame, 60);
    assert_eq!(partitioned.final_frame, 60);
    assert_ne!(
        contiguous.frame_sixty, contiguous.frame_zero,
        "the contiguous run must differ from its own frame-zero projection"
    );
    assert_ne!(
        partitioned.frame_sixty, partitioned.frame_zero,
        "the partitioned run must differ from its own frame-zero projection"
    );
    assert_eq!(
        contiguous.frame_sixty, partitioned.frame_sixty,
        "one 60-frame step and two 30-frame steps must produce bit-identical complete \
         public NodeFile projections"
    );
}

fn observe_partition(frame_batches: &[u32]) -> PartitionObservation {
    let (mut scope, _) = installed_scope("falling_body");
    let source_identity = scope.plan().fixture().clone();
    let scenario_root = install_planned_workspace(&mut scope);
    let world_path = scope
        .fixture()
        .unwrap()
        .working_root()
        .join("assets/worlds/main.acacia");
    let authored = parse_node_file(&read_node_file(&world_path).unwrap()).unwrap();

    assert_eq!(
        scope.runtime_play().unwrap().installation().clock(),
        InstalledClockControl::FixedSeconds {
            seconds_bits: (1.0_f32 / 60.0).to_bits(),
        },
        "each isolated run must install the exact reviewed 1/60-second timestep"
    );
    let entered = scope.runtime_play_mut().unwrap().enter(&authored).unwrap();
    assert_eq!(entered.frame, 0);
    let frame_zero =
        project_complete_node_file(&scope.runtime_play().unwrap().snapshot().unwrap()).unwrap();

    let mut final_frame = entered.frame;
    for frames in frame_batches {
        final_frame = scope
            .runtime_play_mut()
            .unwrap()
            .step(*frames)
            .unwrap()
            .frame;
    }
    let frame_sixty =
        project_complete_node_file(&scope.runtime_play().unwrap().snapshot().unwrap()).unwrap();

    let teardown = scope.teardown().unwrap();
    assert!(teardown.is_success(), "{teardown}");
    assert!(
        !scenario_root.exists(),
        "scenario teardown must remove {}",
        scenario_root.display()
    );
    source_identity
        .validate_current_source()
        .expect("falling_body source path, bytes, digests, and permission modes must be unchanged");

    PartitionObservation {
        scenario_root,
        final_frame,
        frame_zero,
        frame_sixty,
    }
}
