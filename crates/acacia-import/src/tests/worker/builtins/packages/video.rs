use acacia_asset::Importer;

#[test]
fn animated_gif_is_owned_by_the_video_importer_in_the_production_catalog() {
    let video = acacia_video_import::VideoImporter;
    let catalog = acacia_asset::ImporterCatalog::new(vec![
        acacia_asset::ImporterCatalogEntry::from_importer(
            &acacia_rendering_import::ImageImporter::default(),
            acacia_asset::ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .expect("declare image importer"),
        acacia_asset::ImporterCatalogEntry::from_importer(
            &video,
            acacia_asset::ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .expect("declare video importer"),
    ])
    .expect("image and video importers have distinct extension ownership");

    let binding = catalog
        .default_binding_for_source(std::path::Path::new("animation.gif"))
        .expect("animated GIF has a catalog owner");
    assert_eq!(binding.importer_id(), video.metadata().id);
}
