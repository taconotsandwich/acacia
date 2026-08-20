#[cfg(feature = "codecs")]
#[test]
fn integration_load_through_server() {
    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);

    let png_bytes = minimal_2x2_png();
    let id = AssetId::new();
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(
        id,
        Texture::TYPE_NAME,
        "test.png",
        Some("project://assets/test.png"),
    );
    server.add_catalog(catalog);
    let handle = server.load_from_bytes::<Texture>(id, &png_bytes);

    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
    let img = handle.get().unwrap();
    assert_eq!(img.width, 2);
    assert_eq!(img.height, 2);
}
