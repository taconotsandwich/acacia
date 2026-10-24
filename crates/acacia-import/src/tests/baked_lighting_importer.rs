use super::*;
use acacia_core::AssetId;
use acacia_light3d::ProbeVolumeSample;

#[test]
fn native_bake_outputs_are_validated_and_published_with_runtime_types() {
    let cube = ReflectionProbeData::new(1, 1, vec![0; 24])
        .unwrap()
        .encode();
    let probes = ProbeVolumeData::from_samples([2; 3], &[ProbeVolumeSample::default(); 8])
        .unwrap()
        .encode();
    for (extension, bytes, type_name) in [
        ("cube", cube, ReflectionProbeData::TYPE_NAME),
        ("probes", probes, ProbeVolumeData::TYPE_NAME),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join(format!("baked.{extension}"));
        fs::write(&source, &bytes).unwrap();
        let request = crate::test_support::execute_request(
            AssetId::new(),
            source.to_string_lossy().into_owned(),
            directory
                .path()
                .join("cache")
                .to_string_lossy()
                .into_owned(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = BakedLightingImporter.execute(&request, &mut ()).unwrap();
        assert_eq!(result.outputs[0].type_name, type_name);
        assert_eq!(fs::read(&result.outputs[0].output_path).unwrap(), bytes);
        fs::write(&source, &bytes[..bytes.len() - 1]).unwrap();
        assert!(
            BakedLightingImporter.execute(&request, &mut ()).is_err(),
            "truncated native data must not be published"
        );
    }
}
