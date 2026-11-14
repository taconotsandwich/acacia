use std::path::Path;

use acacia_asset::ImportTarget;
use acacia_core::Asset;
use acacia_light3d::{LightmapData, ProbeVolumeData, ProbeVolumeSample, ReflectionProbeData};
use uuid::Uuid;

#[test]
fn saved_scene_lighting_outputs_enter_the_runtime_catalog_through_the_worker() {
    let project = tempfile::tempdir().unwrap();
    let service = crate::support::import_service(
        project.path(),
        ImportTarget::default(),
        &["acacia-rendering3d"],
    );
    let scene = Path::new("assets/room.acacia");
    let cube = ReflectionProbeData::new(1, 1, vec![0; 24]).unwrap();
    let probes = ProbeVolumeData::from_samples([2; 3], &[ProbeVolumeSample::default(); 8]).unwrap();
    let lightmap = LightmapData::from_samples([1; 2], &[ProbeVolumeSample::default()]).unwrap();
    // Each source as the bake publishes it, at the key the renderer loads.
    for (relative, text, bytes, type_name) in [
        (
            ReflectionProbeData::baked_path(scene, Uuid::from_u128(1)),
            cube.to_source().unwrap(),
            cube.encode().unwrap(),
            ReflectionProbeData::TYPE_NAME,
        ),
        (
            ProbeVolumeData::baked_path(scene, Uuid::from_u128(2)),
            probes.to_source().unwrap(),
            probes.encode().unwrap(),
            ProbeVolumeData::TYPE_NAME,
        ),
        (
            LightmapData::baked_path(scene, Uuid::from_u128(3)),
            lightmap.to_source().unwrap(),
            lightmap.encode().unwrap(),
            LightmapData::TYPE_NAME,
        ),
    ] {
        let source = project.path().join(&relative);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, text).unwrap();
        let imported = service.import_file(&source).unwrap();
        assert!(imported.executed);
        assert_eq!(imported.artifacts.len(), 1);
        assert_eq!(
            std::fs::read(&imported.artifacts[0].output_path).unwrap(),
            bytes
        );
        let transaction = service.begin().unwrap();
        let entry = transaction
            .registry()
            .lookup_by_path(relative.to_str().unwrap())
            .unwrap();
        assert_eq!(entry.type_name(), type_name);
        drop(transaction);
        assert!(service.import_file(&source).unwrap().is_skipped());
    }
}
