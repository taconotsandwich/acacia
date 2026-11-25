use std::path::Path;

use acacia_asset::ImportTarget;
use serde::Serialize;
use uuid::Uuid;

const REFLECTION_PROBE_TYPE_NAME: &str = "acacia.light3d.reflectionprobedata";
const PROBE_VOLUME_TYPE_NAME: &str = "acacia.light3d.probevolumedata";
const LIGHTMAP_TYPE_NAME: &str = "acacia.light3d.lightmapdata";

#[derive(Serialize)]
struct ReflectionProbePayload {
    face_size: u32,
    mip_count: u32,
    rgba16_float: Vec<u16>,
}

#[derive(Serialize)]
struct ProbeVolumePayload {
    counts: [u32; 3],
    rgba16_float: Vec<u16>,
}

#[derive(Serialize)]
struct LightmapPayload {
    size: [u32; 2],
    rgba16_float: Vec<u16>,
}

#[derive(Serialize)]
struct LightingSource<'a, T> {
    #[serde(rename = "type")]
    type_name: &'static str,
    #[serde(flatten)]
    payload: &'a T,
}

fn source<T: Serialize>(type_name: &'static str, payload: &T) -> String {
    toml::to_string(&LightingSource { type_name, payload }).expect("serialize lighting source")
}

fn encoded<T: Serialize>(type_name: &'static str, payload: &T) -> Vec<u8> {
    acacia_binary::typed_payload::encode(type_name, payload).expect("encode lighting payload")
}

#[test]
fn saved_scene_lighting_outputs_enter_the_runtime_catalog_through_the_worker() {
    let project = tempfile::tempdir().unwrap();
    let service = crate::import_support::import_service(
        project.path(),
        ImportTarget::default(),
        &["acacia-rendering3d"],
    );
    let scene = Path::new("assets/room.acacia");
    let cube = ReflectionProbePayload {
        face_size: 1,
        mip_count: 1,
        rgba16_float: vec![0; 24],
    };
    let probes = ProbeVolumePayload {
        counts: [2; 3],
        rgba16_float: vec![0; 160],
    };
    let lightmap = LightmapPayload {
        size: [1; 2],
        rgba16_float: vec![0; 16],
    };
    // Each source as the bake publishes it, at the key the renderer loads.
    for (relative, text, bytes, type_name) in [
        (
            scene.with_extension(format!(
                "lighting-reflection-{}.acaciadata",
                Uuid::from_u128(1)
            )),
            source(REFLECTION_PROBE_TYPE_NAME, &cube),
            encoded(REFLECTION_PROBE_TYPE_NAME, &cube),
            REFLECTION_PROBE_TYPE_NAME,
        ),
        (
            scene.with_extension(format!("lighting-probes-{}.acaciadata", Uuid::from_u128(2))),
            source(PROBE_VOLUME_TYPE_NAME, &probes),
            encoded(PROBE_VOLUME_TYPE_NAME, &probes),
            PROBE_VOLUME_TYPE_NAME,
        ),
        (
            scene.with_extension(format!(
                "lighting-lightmap-{}.acaciadata",
                Uuid::from_u128(3)
            )),
            source(LIGHTMAP_TYPE_NAME, &lightmap),
            encoded(LIGHTMAP_TYPE_NAME, &lightmap),
            LIGHTMAP_TYPE_NAME,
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
