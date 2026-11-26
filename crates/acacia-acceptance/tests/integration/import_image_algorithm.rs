use std::fs;

use acacia_asset::{AssetKey, ImportManifest, ImportTarget, ProjectImportStore};
use image::ImageEncoder;

const PREVIOUS_IMAGE_ALGORITHM: &str = "atex-binary-value-acaciadata";

#[test]
fn an_image_imported_by_the_previous_image_algorithm_reimports() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).expect("create asset directory");
    let source = asset_dir.join("icon.png");
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            &[255, 255, 255, 192].repeat(13 * 10),
            13,
            10,
            image::ExtendedColorType::Rgba8,
        )
        .expect("encode icon");
    fs::write(&source, png).expect("write icon");
    let target = ImportTarget::default();

    let service = crate::import_support::import_service(
        project.path(),
        target.clone(),
        &["acacia-rendering"],
    );
    let id = service.import_file(&source).expect("import icon").asset_id;
    let transaction = service.begin().expect("inspect current import");
    let source_key = AssetKey::project("assets/icon.png").unwrap();
    let current_algorithm = transaction
        .manifest()
        .get(&source_key)
        .expect("icon record")
        .action
        .importer()
        .algorithm_version()
        .to_owned();
    drop(transaction);
    let store = ProjectImportStore::open(project.path()).expect("open import store");
    let manifest = store
        .manifest(&target)
        .expect("current import manifest")
        .to_toml()
        .expect("serialize manifest");
    let current = format!("\"{current_algorithm}\"");
    assert_eq!(
        manifest.matches(&current).count(),
        2,
        "the record names the image algorithm as its version and its variant"
    );
    let mut write = ProjectImportStore::begin_write(project.path()).expect("rewrite manifest");
    *write.manifest_mut(&target) = ImportManifest::from_toml(
        &manifest.replace(&current, &format!("\"{PREVIOUS_IMAGE_ALGORITHM}\"")),
    )
    .expect("record the previous image algorithm");
    write.commit().expect("save the previous record");
    drop(service);

    let reloaded =
        crate::import_support::import_service(project.path(), target, &["acacia-rendering"]);
    assert_eq!(
        reloaded
            .stale_assets()
            .expect("evaluate the previous record"),
        vec![id],
        "an image imported by the previous algorithm must be stale"
    );

    let outcome = reloaded.import_file(&source).expect("reimport icon");
    assert!(outcome.executed);
    let transaction = reloaded.begin().expect("inspect reimport");
    let record = transaction
        .manifest()
        .get(&source_key)
        .expect("icon record");
    assert_eq!(
        record.action.importer().algorithm_version(),
        current_algorithm
    );
    drop(transaction);
    assert!(
        reloaded
            .stale_assets()
            .expect("evaluate the new record")
            .is_empty()
    );
}
