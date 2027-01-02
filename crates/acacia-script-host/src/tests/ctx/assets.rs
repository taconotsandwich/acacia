//! Loading an asset from a script and reading it back.
//!
//! Driven against a real [`World`](acacia_ecs::World) holding a real
//! `AssetServer`, with the seam a host installs
//! ([`AssetSeam::local`](crate::ctx::AssetSeam::local)), so what these pin is the
//! whole path a script actually takes: the context reaches the world, the seam
//! reaches the handle table, and the handle owns what it took from it.
//!
//! Every asset is made resident up front through `load_from_bytes`, so the load
//! under test resolves against the residency map instead of racing a provider -
//! the point here is the surface, not the loader's own asynchrony.
//!
//! Without the `assets` feature there is no table to reach and no
//! [`AssetSeam::local`](crate::ctx::AssetSeam::local) to install, so the surface
//! answers [`AssetError::Unavailable`](crate::ctx::AssetError::Unavailable)
//! throughout; that build has its own module at the bottom.

#[cfg(feature = "assets")]
mod with_the_asset_stack {
    use acacia_core::{Asset, AssetId, AssetRef, AssetState, PackCompression};
    use acacia_ecs::{Access, World, WorldAccess};
    use acacia_loader::catalog::{Catalog, CatalogEntry, GroupDescriptor, GroupId};
    use acacia_loader::{AssetServer, Bytes, BytesLoader, Text, TextLoader};
    use acacia_scripting_core::assets::asset_handles;

    use crate::ctx::{AssetError, AssetSeam, Assets, ScriptCtx, ScriptSeams};
    use crate::mask::Callback;

    const TEXT_KEY: &str = "project://assets/texts/story.txt";
    const BINARY_KEY: &str = "project://assets/blobs/save.dat";
    const BROKEN_KEY: &str = "project://assets/texts/broken.txt";

    /// A catalog assembled entry by entry, so a test can state the one thing it
    /// needs stated - which asset type an id is filed under - without going
    /// through an authored file.
    pub(super) struct TestCatalog {
        entries: Vec<CatalogEntry>,
        groups: Vec<GroupDescriptor>,
    }

    impl TestCatalog {
        pub(super) fn new() -> Self {
            Self {
                entries: Vec::new(),
                groups: vec![GroupDescriptor {
                    id: GroupId(1),
                    file: "group.bin".to_string(),
                    compression: PackCompression::None,
                    always_loaded: false,
                }],
            }
        }

        pub(super) fn with_entry(self, id: AssetId, key: &str, type_name: &str) -> Self {
            self.with_linked_entry(id, key, type_name, &[], &[])
        }

        /// An entry that also declares catalog dependencies and labels.
        pub(super) fn with_linked_entry(
            mut self,
            id: AssetId,
            key: &str,
            type_name: &str,
            dependencies: &[AssetId],
            labels: &[&str],
        ) -> Self {
            self.entries.push(CatalogEntry {
                asset_id: id,
                type_name: type_name.to_string(),
                content_group: GroupId(1),
                offset: 0,
                compressed_size: 0,
                uncompressed_size: 0,
                dependencies: dependencies.to_vec(),
                keys: vec![key.to_string()],
                labels: labels.iter().map(|label| label.to_string()).collect(),
            });
            self
        }
    }

    impl Catalog for TestCatalog {
        fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
            self.entries.iter().find(|entry| entry.asset_id == id)
        }

        fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
            self.entries
                .iter()
                .find(|entry| entry.keys.iter().any(|entry_key| entry_key == key))
        }

        fn resolve_label(&self, label: &str) -> Vec<&CatalogEntry> {
            self.entries
                .iter()
                .filter(|entry| entry.labels.iter().any(|entry_label| entry_label == label))
                .collect()
        }

        fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
            self.groups.iter().find(|group| group.id == id)
        }

        fn all_entries(&self) -> &[CatalogEntry] {
            &self.entries
        }
    }

    /// The three assets every test here reads: a resident text, a resident
    /// binary, and a text whose loader refused the bytes. Only the two ids a
    /// test names directly are carried out; the refused one is reached by key.
    struct Fixture {
        world: World,
        text: AssetId,
        binary: AssetId,
    }

    fn fixture() -> Fixture {
        let text = AssetId::new();
        let binary = AssetId::new();
        let broken = AssetId::new();

        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.register_loader(BytesLoader);
        server.add_catalog(
            TestCatalog::new()
                .with_entry(text, TEXT_KEY, Text::TYPE_NAME)
                .with_entry(binary, BINARY_KEY, Bytes::TYPE_NAME)
                .with_entry(broken, BROKEN_KEY, Text::TYPE_NAME),
        );

        assert_eq!(
            server.load_from_bytes::<Text>(text, b"hello").state(),
            AssetState::Loaded
        );
        assert_eq!(
            server.load_from_bytes::<Bytes>(binary, &[1, 2, 3]).state(),
            AssetState::Loaded
        );
        // Not UTF-8, so `TextLoader` refuses it and the handle carries why.
        assert_eq!(
            server.load_from_bytes::<Text>(broken, &[0xff, 0xfe]).state(),
            AssetState::Failed
        );

        let mut world = World::new();
        world.insert_resource(server);
        Fixture { world, text, binary }
    }

    /// The seams a host hands a script: the asset entries point at this image's
    /// own table, which is the table these tests then observe.
    pub(super) fn seams() -> ScriptSeams {
        ScriptSeams::default().with_assets(AssetSeam::local())
    }

    pub(super) fn exclusive_ctx<'w>(world: &'w mut World, seams: &'w ScriptSeams) -> ScriptCtx<'w> {
        let entity = world.spawn();
        ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(world), seams)
    }

    #[test]
    fn node_spawn_uses_the_host_queue_and_survives_dropping_the_asset_handle() {
        use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
        let id = AssetId::new();
        let node_file = acacia_node::NodeFile {
            header: acacia_node::NodeHeader {
                id: uuid::Uuid::new_v4(),
                name: "Actor".into(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: Default::default(),
            },
            nodes: vec![acacia_node::NodeData::general(uuid::Uuid::new_v4(), "Actor")],
        };
        let mut server = AssetServer::new();
        struct NodeFixtureLoader(acacia_node::NodeFile);
        impl acacia_loader::AssetLoader for NodeFixtureLoader {
            type Asset = acacia_node::NodeAsset;
            fn load(
                &self,
                _: &[u8],
                _: &mut acacia_loader::LoadContext,
            ) -> Result<Self::Asset, acacia_loader::AssetError> {
                Ok(acacia_node::engine::node_asset(self.0.clone()))
            }
            fn extensions(&self) -> &[&str] {
                &["acacia"]
            }
        }
        server.register_loader(NodeFixtureLoader(node_file));
        server.add_catalog(TestCatalog::new().with_entry(id, "project://actor", acacia_node::NodeAsset::TYPE_NAME));
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, &[]);
        assert_eq!(loaded.state(), AssetState::Loaded);
        let mut world = World::new();
        world.insert_resource(server);
        acacia_node::ensure_node_runtime(&mut world);
        let seams = seams();
        let mut scope = DeferredWorldScope::enter(&mut world);
        let root = {
            let mut ctx = exclusive_ctx(scope.world(), &seams);
            let asset = Assets::load(&ctx, AssetRef::<acacia_node::NodeAsset>::new(id)).unwrap();
            assert_eq!(asset.asset_ref(), AssetRef::<acacia_node::NodeAsset>::new(id));
            let resolved = Assets::resolve::<acacia_node::NodeAsset>(&ctx, "project://actor").unwrap();
            let by_key = Assets::load(&ctx, resolved).unwrap();
            assert_eq!(by_key.asset_ref(), AssetRef::<acacia_node::NodeAsset>::new(id));
            drop(by_key);
            crate::ctx::World::spawn(&mut ctx, &asset, crate::ctx::SpawnOptions::default()).unwrap()
        };
        assert_eq!(tabled(id), 0);
        assert!(scope.world().is_reserved_entity(root));
        scope.commit();
        assert_eq!(flush_core_commands(&mut world), acacia_scripting_core::StatusCode::Ok);
        assert!(acacia_node::is_node_entity(&world, root));
        assert_eq!(
            world
                .get_component::<acacia_node::NodeInstanceSource>(root)
                .unwrap()
                .asset_id,
            Some(id)
        );
    }

    /// How many entries the host's table holds for `id`.
    ///
    /// The table is process-global and shared with every other test in this
    /// binary, so this counts by asset id rather than reading its length: each
    /// fixture mints fresh ids, and no other test can add an entry for them.
    fn tabled(id: AssetId) -> usize {
        asset_handles()
            .iter()
            .filter(|entry| entry.value().handle().id() == id)
            .count()
    }

    /// The load answers with a handle, and what the handle says about itself is
    /// what the seam says about the entry behind it - not a guess made on this
    /// side from the fact that the load returned.
    #[test]
    fn a_load_by_key_answers_with_a_handle_the_seam_reports_on() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        let asset_ref = Assets::resolve::<Text>(&ctx, TEXT_KEY).expect("the catalog files the key");
        let handle = Assets::load(&ctx, asset_ref).expect("the catalog files the key");

        assert_eq!(handle.asset_ref(), AssetRef::<Text>::new(fixture.text));
        assert_eq!(handle.state(), AssetState::Loaded);
        assert!(handle.is_loaded());
        assert_eq!(handle.progress(), 1.0);
        assert_eq!(handle.text().unwrap(), "hello");
    }

    #[test]
    fn an_unavailable_host_seam_overrides_the_local_asset_stack() {
        let mut fixture = fixture();
        let seams = ScriptSeams::default().with_assets(AssetSeam::unavailable());
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        assert!(matches!(
            Assets::resolve::<Text>(&ctx, TEXT_KEY),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(
            Assets::load(&ctx, AssetRef::<Text>::new(fixture.text)),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(
            Assets::get_path(&ctx, fixture.text),
            Err(AssetError::Unavailable)
        ));
        assert_eq!(tabled(fixture.text), 0);
    }

    /// An unknown key is a refusal a script can branch on, not a handle that
    /// stands for nothing.
    #[test]
    fn an_unknown_key_refuses_the_load() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        assert!(matches!(
            Assets::resolve::<Text>(&ctx, "project://assets/texts/nowhere.txt"),
            Err(AssetError::AssetIdNotFound)
        ));
        assert!(matches!(
            Assets::resolve::<Bytes>(&ctx, TEXT_KEY),
            Err(AssetError::WrongType)
        ));
    }

    /// The claim `T` makes is checked wherever it *can* be checked. An id has a
    /// catalog type name behind it, so a wrong `T` is refused up front - and
    /// refused without taking a reference, which the empty table proves.
    #[test]
    fn a_load_by_id_checks_the_claim_against_the_catalog() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        assert!(matches!(
            Assets::load(&ctx, AssetRef::<Bytes>::new(fixture.text)),
            Err(AssetError::WrongType)
        ));
        assert!(matches!(
            Assets::load(&ctx, AssetRef::<Text>::nil()),
            Err(AssetError::AssetIdNotFound)
        ));
        assert_eq!(tabled(fixture.text), 0, "a refused claim must not take a reference");

        let handle = Assets::load(&ctx, AssetRef::<Text>::new(fixture.text))
            .expect("the claim matches what the catalog recorded");
        assert_eq!(handle.asset_ref(), AssetRef::<Text>::new(fixture.text));
        assert_eq!(handle.text().unwrap(), "hello");
    }

    #[test]
    fn get_loaded_returns_resident_assets_without_starting_a_load_and_checks_type() {
        let unloaded = AssetId::new();
        let anonymous = AssetId::new();
        let mut fixture = fixture();
        {
            let mut server = fixture.world.resource_mut::<AssetServer>();
            server.add_catalog(TestCatalog::new().with_entry(
                unloaded,
                "project://assets/texts/unloaded.txt",
                Text::TYPE_NAME,
            ));
            assert_eq!(
                server.load_from_bytes::<Bytes>(anonymous, &[9, 8, 7]).state(),
                AssetState::Loaded
            );
        }
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        assert!(Assets::get_loaded(&ctx, AssetRef::<Text>::nil()).unwrap().is_none());
        assert!(
            Assets::get_loaded(&ctx, AssetRef::<Text>::new(unloaded))
                .unwrap()
                .is_none()
        );
        let broken_ref = Assets::resolve::<Text>(&ctx, BROKEN_KEY).unwrap();
        assert!(Assets::get_loaded(&ctx, broken_ref).unwrap().is_none());
        assert!(
            Assets::get_loaded(&ctx, AssetRef::<Bytes>::new(fixture.text))
                .unwrap()
                .is_none()
        );

        let loaded = Assets::get_loaded(&ctx, AssetRef::<Text>::new(fixture.text))
            .unwrap()
            .expect("loaded text handle");
        assert_eq!(loaded.text().unwrap(), "hello");
        drop(loaded);

        let anon = Assets::get_loaded(&ctx, AssetRef::<Bytes>::new(anonymous))
            .unwrap()
            .expect("loaded anonymous bytes handle");
        assert_eq!(anon.bytes().unwrap(), vec![9, 8, 7]);
        drop(anon);
        drop(ctx);

        assert!(
            fixture
                .world
                .resource::<AssetServer>()
                .get_untyped_handle(unloaded)
                .is_none(),
            "get_loaded must never start a load for an unloaded asset"
        );
    }

    #[test]
    fn compatibility_resident_count_reload_and_add_catalog_work_through_assets() {
        use acacia_binary::binary_io::{write_str, write_u16, write_u32, write_u64};

        let mut fixture = fixture();
        let seams = seams();
        let mut ctx = exclusive_ctx(&mut fixture.world, &seams);

        assert!(!Assets::is_compatible(&ctx, AssetRef::<Text>::nil()).unwrap());
        assert!(Assets::is_compatible(&ctx, AssetRef::<Text>::new(fixture.text)).unwrap());
        assert!(!Assets::is_compatible(&ctx, AssetRef::<Bytes>::new(fixture.text)).unwrap());
        assert_eq!(
            Assets::is_compatible(&ctx, AssetRef::<Text>::new(AssetId::new())),
            Err(AssetError::AssetIdNotFound)
        );

        assert_eq!(Assets::resident_count::<Text>(&ctx).unwrap(), 2);
        assert_eq!(Assets::resident_count::<Bytes>(&ctx).unwrap(), 1);

        Assets::reload(&ctx, AssetRef::<Text>::new(fixture.text), b"reloaded").unwrap();
        let reloaded = Assets::get_loaded(&ctx, AssetRef::<Text>::new(fixture.text))
            .unwrap()
            .unwrap();
        assert_eq!(reloaded.text().unwrap(), "reloaded");
        drop(reloaded);
        assert_eq!(
            Assets::reload(&ctx, AssetRef::<Text>::nil(), b"x"),
            Err(AssetError::AssetIdNotFound)
        );

        assert_eq!(Assets::add_catalog(&mut ctx, &[]), Err(AssetError::InvalidCatalog));
        assert_eq!(Assets::add_catalog(&mut ctx, b"bogus"), Err(AssetError::InvalidCatalog));

        let dlc_id = AssetId::new();
        let dlc_key = "project://dlc/extra.txt";
        let mut dlc_bytes = Vec::new();
        dlc_bytes.extend_from_slice(b"ACAT");
        write_u32(&mut dlc_bytes, 0);
        write_u32(&mut dlc_bytes, 1);
        dlc_bytes.extend_from_slice(dlc_id.value().as_bytes());
        write_str(&mut dlc_bytes, Text::TYPE_NAME).unwrap();
        write_u32(&mut dlc_bytes, 9);
        write_u64(&mut dlc_bytes, 0);
        write_u32(&mut dlc_bytes, 0);
        write_u32(&mut dlc_bytes, 0);
        write_u16(&mut dlc_bytes, 0);
        write_u16(&mut dlc_bytes, 1);
        write_str(&mut dlc_bytes, dlc_key).unwrap();
        write_u16(&mut dlc_bytes, 0);
        write_u32(&mut dlc_bytes, 1);
        write_u32(&mut dlc_bytes, 9);
        write_str(&mut dlc_bytes, "dlc.bin").unwrap();
        dlc_bytes.push(PackCompression::None.to_tag());
        dlc_bytes.push(0);
        Assets::add_catalog(&mut ctx, &dlc_bytes).unwrap();
        assert_eq!(Assets::resolve::<Text>(&ctx, dlc_key).unwrap(), AssetRef::new(dlc_id));
    }

    #[test]
    #[should_panic(expected = "Assets::add_catalog")]
    fn declared_script_cannot_add_catalog() {
        let mut fixture = fixture();
        let seams = seams();
        let entity = fixture.world.spawn();
        let access = Access::new();
        let cell = WorldAccess::from_world(&mut fixture.world);
        let mut ctx = ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            cell,
            &access,
            &seams,
            "test_game::Reader",
            Callback::Update,
        );
        let _ = Assets::add_catalog(&mut ctx, b"data");
    }

    /// What the catalog knows about an id, asked without loading it.
    #[test]
    fn the_catalog_answers_for_an_id() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        assert_eq!(
            Assets::get_catalog_type(&ctx, fixture.binary).unwrap(),
            Bytes::TYPE_NAME
        );
        assert_eq!(Assets::get_path(&ctx, fixture.binary).unwrap(), BINARY_KEY);

        let unknown = AssetId::new();
        assert!(matches!(
            Assets::get_catalog_type(&ctx, unknown),
            Err(AssetError::AssetIdNotFound)
        ));
        assert!(matches!(
            Assets::get_path(&ctx, unknown),
            Err(AssetError::AssetIdNotFound)
        ));
    }

    /// Dependencies read both ways off the catalog, and a label or content
    /// group loads every asset it names into one group handle that counts what
    /// arrived and what failed, with the loader's reason for each failure.
    #[test]
    fn labels_groups_and_dependencies_answer_from_the_catalog() {
        let story = AssetId::new();
        let cover = AssetId::new();
        let preface = AssetId::new();
        let broken = AssetId::new();
        let mut server = AssetServer::new();
        server.register_loader(TextLoader);
        server.add_catalog(
            TestCatalog::new()
                .with_linked_entry(story, TEXT_KEY, Text::TYPE_NAME, &[cover], &[])
                .with_linked_entry(
                    cover,
                    "project://assets/texts/cover.txt",
                    Text::TYPE_NAME,
                    &[],
                    &["intro", "art"],
                )
                .with_linked_entry(
                    preface,
                    "project://assets/texts/preface.txt",
                    Text::TYPE_NAME,
                    &[],
                    &["intro"],
                )
                .with_linked_entry(broken, BROKEN_KEY, Text::TYPE_NAME, &[], &["art"]),
        );
        for (id, bytes) in [(cover, b"cover".as_slice()), (preface, b"preface".as_slice())] {
            assert_eq!(server.load_from_bytes::<Text>(id, bytes).state(), AssetState::Loaded);
        }
        assert_eq!(
            server.load_from_bytes::<Text>(broken, &[0xff, 0xfe]).state(),
            AssetState::Failed
        );
        let mut world = World::new();
        world.insert_resource(server);
        let seams = seams();
        let ctx = exclusive_ctx(&mut world, &seams);

        assert_eq!(Assets::get_dependencies(&ctx, story).unwrap(), vec![cover]);
        assert_eq!(Assets::get_dependencies(&ctx, cover).unwrap(), Vec::<AssetId>::new());
        assert_eq!(Assets::get_dependents(&ctx, cover).unwrap(), vec![story]);

        let intro = Assets::load_label(&ctx, "intro").unwrap();
        assert_eq!(intro.total_count(), 2);
        assert_eq!(intro.loaded_count(), 2);
        assert_eq!(intro.failed_count(), 0);
        assert_eq!(intro.progress(), 1.0);
        assert!(intro.is_done());
        assert!(!intro.has_failed());
        assert!(intro.errors().is_empty());

        let art = Assets::preload_label(&ctx, "art").unwrap();
        assert_eq!((art.total_count(), art.loaded_count(), art.failed_count()), (2, 1, 1));
        assert!(art.is_done());
        assert!(art.has_failed());
        let errors = art.errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].id, broken);
        assert!(!errors[0].message.is_empty());

        let group = Assets::load_group(&ctx, 1).unwrap();
        assert_eq!(group.total_count(), 4);
        assert_eq!(Assets::load_group(&ctx, 2).unwrap().total_count(), 0);

        drop(intro);
        drop(art);
        drop(group);
        assert_eq!(Assets::unload_label(&ctx, "intro").unwrap(), 2);
        assert_eq!(Assets::unload_label(&ctx, "nothing").unwrap(), 0);
    }

    /// The reference is per handle, not per asset: a clone takes one of its own,
    /// so the clone dying leaves the original holding exactly what it held.
    #[test]
    fn a_clone_holds_its_own_reference() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        let asset_ref = Assets::resolve::<Text>(&ctx, TEXT_KEY).expect("the key resolves");
        let handle = Assets::load(&ctx, asset_ref).expect("the key resolves");
        assert_eq!(tabled(fixture.text), 1);

        let clone = handle.clone();
        assert_eq!(clone.asset_ref(), handle.asset_ref());
        assert_eq!(clone.text().unwrap(), "hello");
        drop(clone);

        assert_eq!(tabled(fixture.text), 1, "the original still holds its own");
        assert_eq!(handle.state(), AssetState::Loaded);
        assert_eq!(handle.text().unwrap(), "hello");
    }

    /// Dropping the last handle gives the last reference back, and the host
    /// forgets the entry - read out of the table itself, not assumed.
    #[test]
    fn dropping_the_last_handle_releases_it() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        let asset_ref = Assets::resolve::<Text>(&ctx, TEXT_KEY).expect("the key resolves");
        let handle = Assets::load(&ctx, asset_ref).expect("the key resolves");
        assert_eq!(tabled(fixture.text), 1);

        drop(handle);

        assert_eq!(tabled(fixture.text), 0, "the last reference went back");
    }

    /// The payload accessors answer for the asset the host really holds, so
    /// asking a text asset for bytes fails instead of reinterpreting it.
    #[test]
    fn a_payload_of_the_wrong_kind_fails_rather_than_answering() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        let text = Assets::load(&ctx, Assets::resolve::<Text>(&ctx, TEXT_KEY).unwrap()).unwrap();
        let binary = Assets::load(&ctx, Assets::resolve::<Bytes>(&ctx, BINARY_KEY).unwrap()).unwrap();

        assert_eq!(text.text().unwrap(), "hello");
        assert!(matches!(text.bytes(), Err(AssetError::NotLoaded)));

        assert_eq!(binary.bytes().unwrap(), vec![1, 2, 3]);
        assert!(matches!(binary.text(), Err(AssetError::NotLoaded)));
    }

    /// A handle carries its load error and nothing else: a healthy one has no
    /// message to give, and a failed one gives the loader's own.
    #[test]
    fn only_a_failed_handle_carries_a_message() {
        let mut fixture = fixture();
        let seams = seams();
        let ctx = exclusive_ctx(&mut fixture.world, &seams);

        let healthy = Assets::load(&ctx, Assets::resolve::<Text>(&ctx, TEXT_KEY).unwrap()).unwrap();
        assert_eq!(healthy.state(), AssetState::Loaded);
        assert_eq!(healthy.error(), None);

        let broken = Assets::load(&ctx, Assets::resolve::<Text>(&ctx, BROKEN_KEY).unwrap()).unwrap();
        assert_eq!(broken.state(), AssetState::Failed);
        let message = broken.error().expect("a failed load carries its message");
        assert!(
            !message.is_empty(),
            "the failure message must say something: {message:?}"
        );
        assert!(matches!(broken.text(), Err(AssetError::NotLoaded)));
    }

    /// The asset axis has no access declaration to make, so a declared script
    /// reaches it over an *empty* `Access` - no widening, no designed violation.
    /// This is the executed form of that decision.
    #[test]
    fn a_declared_script_loads_without_declaring_anything() {
        let mut fixture = fixture();
        let seams = seams();
        let entity = fixture.world.spawn();
        let access = Access::new();

        let cell = WorldAccess::from_world(&mut fixture.world);
        // `cell` wraps the live world; `access`, `seams` and the name outlive
        // `ctx`, and nothing else touches the world while it is held.
        let ctx = ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            cell,
            &access,
            &seams,
            "test_game::Reader",
            Callback::Update,
        );

        let handle = Assets::load(&ctx, Assets::resolve::<Text>(&ctx, TEXT_KEY).unwrap()).unwrap();
        assert_eq!(handle.text().unwrap(), "hello");
        assert_eq!(Assets::get_path(&ctx, fixture.text).unwrap(), TEXT_KEY);
    }
}

#[cfg(feature = "assets")]
#[path = "assets/data.rs"]
mod data;

/// A build with no asset stack of its own and no host seam installed still
/// answers every world-side entry, with a failure a script can branch on rather
/// than a panic or a handle standing for nothing. There is no handle to test the
/// other half on, because no load can hand one out.
#[cfg(not(feature = "assets"))]
mod without_the_asset_stack {
    use acacia_core::{AssetId, AssetRef};
    use acacia_ecs::{World, WorldAccess};
    use acacia_loader::Text;

    use crate::ctx::{AssetError, Assets, ScriptCtx, ScriptSeams};

    #[test]
    fn every_entry_is_unavailable() {
        let mut world = World::new();
        let entity = world.spawn();
        let seams = ScriptSeams::default();
        let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        let id = AssetId::new();
        let asset = AssetRef::<Text>::new(id);

        assert!(matches!(
            Assets::resolve::<Text>(&ctx, "project://assets/texts/story.txt"),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(Assets::load(&ctx, asset), Err(AssetError::Unavailable)));
        assert!(matches!(Assets::get_loaded(&ctx, asset), Err(AssetError::Unavailable)));
        assert!(matches!(
            Assets::is_compatible(&ctx, asset),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(
            Assets::reload(&ctx, asset, b"next"),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(
            Assets::resident_count::<Text>(&ctx),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(
            Assets::add_catalog(&mut ctx, &[1]),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(
            Assets::get_catalog_type(&ctx, id),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(Assets::get_path(&ctx, id), Err(AssetError::Unavailable)));
        assert!(matches!(
            Assets::get_dependencies(&ctx, id),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(Assets::get_dependents(&ctx, id), Err(AssetError::Unavailable)));
        assert!(matches!(
            Assets::load_label(&ctx, "intro"),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(
            Assets::preload_label(&ctx, "intro"),
            Err(AssetError::Unavailable)
        ));
        assert!(matches!(Assets::load_group(&ctx, 1), Err(AssetError::Unavailable)));
        assert!(matches!(
            Assets::unload_label(&ctx, "intro"),
            Err(AssetError::Unavailable)
        ));
    }
}
