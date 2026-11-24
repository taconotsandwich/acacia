use super::super::AcaciaDataImporter;
use super::*;
use acacia_asset::Importer;
use acacia_core::AssetId;
use acacia_light3d::ProbeVolumeSample;
use std::fs;

#[test]
fn lighting_sources_publish_validated_typed_payloads() {
    let cube = ReflectionProbeData::new(1, 1, vec![0; 24]).unwrap();
    let probes = ProbeVolumeData::from_samples([2; 3], &[ProbeVolumeSample::default(); 8]).unwrap();
    let lightmap = LightmapData::from_samples([1; 2], &[ProbeVolumeSample::default()]).unwrap();
    for (source, expected, type_name) in [
        (
            cube.to_source().unwrap(),
            cube.encode().unwrap(),
            ReflectionProbeData::TYPE_NAME,
        ),
        (
            probes.to_source().unwrap(),
            probes.encode().unwrap(),
            ProbeVolumeData::TYPE_NAME,
        ),
        (
            lightmap.to_source().unwrap(),
            lightmap.encode().unwrap(),
            LightmapData::TYPE_NAME,
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("baked.acaciadata");
        fs::write(&path, &source).unwrap();
        let request = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            path.to_string_lossy().into_owned(),
            directory
                .path()
                .join("cache")
                .to_string_lossy()
                .into_owned(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = AcaciaDataImporter::test_default()
            .execute(&request, &mut ())
            .unwrap();
        assert_eq!(result.outputs[0].type_name, type_name);
        assert!(result.outputs[0].output_path.ends_with(".acaciadata"));
        assert_eq!(fs::read(&result.outputs[0].output_path).unwrap(), expected);
        fs::write(
            &path,
            source.replace("rgba16_float = [", "rgba16_float = [70000,"),
        )
        .unwrap();
        assert!(
            AcaciaDataImporter::test_default()
                .execute(&request, &mut ())
                .is_err()
        );
    }
}
