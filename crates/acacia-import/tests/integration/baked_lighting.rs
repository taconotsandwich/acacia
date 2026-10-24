use acacia_asset::ImportTarget;
use acacia_core::Asset;
use acacia_light3d::{ProbeVolumeData, ProbeVolumeSample, ReflectionProbeData};

#[test]
fn saved_scene_lighting_outputs_enter_the_runtime_catalog_through_the_worker() {
    let project = tempfile::tempdir().unwrap();
    let service = crate::support::import_service(
        project.path(),
        ImportTarget::default(),
        &["acacia-rendering3d"],
    );
    let cube = ReflectionProbeData::new(1, 1, vec![0; 24])
        .unwrap()
        .encode();
    let probes = ProbeVolumeData::from_samples([2; 3], &[ProbeVolumeSample::default(); 8])
        .unwrap()
        .encode();
    for (relative, bytes, type_name) in [
        (
            "assets/room.lighting.acaciadata/reflections/00000000-0000-0000-0000-000000000001.cube",
            cube,
            ReflectionProbeData::TYPE_NAME,
        ),
        (
            "assets/room.lighting.acaciadata/probes/00000000-0000-0000-0000-000000000002.probes",
            probes,
            ProbeVolumeData::TYPE_NAME,
        ),
    ] {
        let source = project.path().join(relative);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, &bytes).unwrap();
        let imported = service.import_file(&source).unwrap();
        assert!(imported.executed);
        assert_eq!(imported.artifacts.len(), 1);
        assert_eq!(
            std::fs::read(&imported.artifacts[0].output_path).unwrap(),
            bytes
        );
        let transaction = service.begin().unwrap();
        let entry = transaction.registry().lookup_by_path(relative).unwrap();
        assert_eq!(entry.type_name(), type_name);
        drop(transaction);
        assert!(service.import_file(&source).unwrap().is_skipped());
    }
}
