// -----------------------------------------------------------------------
// Stand-in loader tests
// -----------------------------------------------------------------------

/// Another Rust type under the text asset's catalog name.
struct OpaqueText;
impl acacia_core::Resource for OpaqueText {}
impl Asset for OpaqueText {
    const TYPE_NAME: &'static str = TextAsset::TYPE_NAME;
}

struct OpaqueTextStandIn;
impl AssetLoader for OpaqueTextStandIn {
    type Asset = OpaqueText;
    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<OpaqueText, AssetError> {
        Ok(OpaqueText)
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

struct TextStandIn;
impl AssetLoader for TextStandIn {
    type Asset = TextAsset;
    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        Ok(TextAsset {
            content: "stand-in".to_string(),
        })
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

/// `server` with one authored text, and its id.
fn with_authored_text(mut server: AssetServer) -> (AssetServer, AssetId) {
    let id = AssetId::new();
    let (toml, provider) = make_dep_catalog(&[(id, "authored", &[])]);
    server.add_catalog(TomlCatalog::from_toml(&toml).unwrap());
    server.add_provider(provider);
    (server, id)
}

/// What the text loads as when another asset depends on it.
fn text_as_dependency(server: AssetServer) -> Result<Arc<TextAsset>, AssetError> {
    let (server, id) = with_authored_text(server);
    server.load_dependency(id)?;
    let handle = server
        .get_handle::<TextAsset>(id)
        .expect("the dependency loads as the text's own type");
    let start = std::time::Instant::now();
    while handle.state() == AssetState::Loading {
        assert!(
            start.elapsed() < core::time::Duration::from_secs(5),
            "timed out waiting for the dependency"
        );
        std::thread::sleep(core::time::Duration::from_millis(1));
    }
    Ok(handle.get().expect("the dependency is loaded"))
}

#[test]
fn a_stand_in_serves_a_type_without_a_loader() {
    let mut server = AssetServer::new();
    server.register_stand_in_loader(TextStandIn);

    assert_eq!(server.loader_type_names().collect::<Vec<_>>(), ["TextAsset"]);
    assert_eq!(text_as_dependency(server).unwrap().content, "stand-in");
}

#[test]
fn a_loader_takes_the_place_of_a_stand_in_in_either_order() {
    let mut stand_in_first = AssetServer::new();
    stand_in_first.register_stand_in_loader(TextStandIn);
    stand_in_first.register_loader(TextLoader);
    assert_eq!(text_as_dependency(stand_in_first).unwrap().content, "authored");

    let mut loader_first = AssetServer::new();
    loader_first.register_loader(TextLoader);
    loader_first.register_stand_in_loader(TextStandIn);
    assert_eq!(text_as_dependency(loader_first).unwrap().content, "authored");
}

#[test]
fn a_dependency_loads_as_the_loaders_type_when_a_stand_in_has_another() {
    let mut stand_in_first = AssetServer::new();
    stand_in_first.register_stand_in_loader(OpaqueTextStandIn);
    stand_in_first.register_loader(TextLoader);
    assert_eq!(text_as_dependency(stand_in_first).unwrap().content, "authored");

    let mut loader_first = AssetServer::new();
    loader_first.register_loader(TextLoader);
    loader_first.register_stand_in_loader(OpaqueTextStandIn);
    assert_eq!(text_as_dependency(loader_first).unwrap().content, "authored");
}

#[test]
fn a_loader_keeps_every_extension_of_its_type_beside_a_stand_in() {
    let mut server = AssetServer::new();
    server.register_stand_in_loader(TextStandIn);
    server.register_loader(ExtALoader);
    server.register_loader(ExtBLoader);

    let registrations = &server.loaders[&::core::any::TypeId::of::<TextAsset>()];
    assert_eq!(
        registrations
            .iter()
            .flat_map(|registration| &registration.extensions)
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
}

#[test]
fn a_world_that_requires_a_loader_refuses_a_stand_in_in_either_order() {
    let mut stand_in_first = AssetServer::new();
    stand_in_first.register_stand_in_loader(TextStandIn);
    crate::engine::require_loader::<TextAsset>(&mut stand_in_first);

    let mut required_first = AssetServer::new();
    crate::engine::require_loader::<TextAsset>(&mut required_first);
    crate::engine::register_stand_in_loader(&mut required_first, TextStandIn);

    for server in [stand_in_first, required_first] {
        assert_eq!(server.loader_type_names().count(), 0);
        let (server, id) = with_authored_text(server);
        assert!(matches!(server.load_dependency(id), Err(AssetError::NoLoader(_))));
        let handle = server.load::<TextAsset>(id);
        assert_eq!(handle.state(), AssetState::Failed);
        assert!(matches!(handle.error().as_deref(), Some(AssetError::NoLoader(_))));
    }
}

#[test]
fn a_required_loader_serves_its_type() {
    let mut server = AssetServer::new();
    crate::engine::require_loader::<TextAsset>(&mut server);
    server.register_loader(TextLoader);

    assert_eq!(text_as_dependency(server).unwrap().content, "authored");
}

#[test]
fn the_first_of_two_stand_ins_serves() {
    let mut server = AssetServer::new();
    server.register_stand_in_loader(TextStandIn);
    server.register_stand_in_loader(OpaqueTextStandIn);

    assert_eq!(text_as_dependency(server).unwrap().content, "stand-in");
}
