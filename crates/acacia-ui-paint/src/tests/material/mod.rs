use super::*;
use acacia_loader::DevelopmentCatalog;

#[test]
fn resolve_texture_key_handles_catalog_keys_uuids_and_sentinels() {
    let mut server = AssetServer::new();
    let tex_id = AssetId::new();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(
        tex_id,
        acacia_image::Texture::TYPE_NAME,
        "green.atex",
        Some("assets/green.png"),
    );
    server.add_catalog(catalog);

    assert_eq!(resolve_texture_key(&server, "assets/green.png"), Some(tex_id));
    assert_eq!(resolve_texture_key(&server, &format!("asset:{tex_id}")), Some(tex_id));
    assert_eq!(resolve_texture_key(&server, &tex_id.to_string()), Some(tex_id));
    assert_eq!(resolve_texture_key(&server, ""), None);
    assert_eq!(resolve_texture_key(&server, "none"), None);
    assert_eq!(resolve_texture_key(&server, "NONE"), None);
    assert_eq!(resolve_texture_key(&server, "$tex"), None);
    assert_eq!(resolve_texture_key(&server, "not-a-key-or-uuid"), None);
}
