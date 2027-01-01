use super::*;

use acacia_render::ViewHistoryStore;

/// A manifest whose Camera3D default renderer authors screen anti-aliasing
/// in `mode`, or leaves the anti-aliasing to the pipeline.
pub fn aa_config(mode: Option<i64>) -> acacia_loader::RendererManifest {
    use acacia_binary::{Table, Value};
    let config = acacia_render::config::AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".into()),
        rendering_path: None,
        settings: Default::default(),
        features: mode
            .into_iter()
            .map(|mode| {
                let mut settings = Table::new();
                settings.insert("mode".into(), Value::Integer(mode));
                acacia_render::AcaciaRenderFeatureConfig {
                    id: "acacia::anti_aliasing".into(),
                    enabled: true,
                    settings,
                    event: None,
                    order: None,
                }
            })
            .collect(),
        drawn_pass_tags: Vec::new(),
    };
    let id = acacia_core::AssetId::from_stable_name("capture-convergence-renderer");
    acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id,
            pipeline: config.to_binary().expect("a renderer config encodes"),
        }],
        defaults: vec![id],
        quality_levels: Vec::new(),
    }
}

pub fn stable_frames(renderer: &ViewportRenderer) -> u64 {
    let store = renderer.app.world.resource::<ViewHistoryStore>();
    store
        .states()
        .find(|(key, _)| key.camera == Some(renderer.camera))
        .unwrap()
        .1
        .get::<acacia_render::RenderConvergence>()
        .unwrap()
        .stable_frames()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    use acacia_core::{Asset, AssetId, AssetState, PackCompression, Resource};
    use acacia_editor::viewport::ViewportSurfaceKind;
    use acacia_loader::{
        AssetError, AssetLoader, AssetProvider, AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId, Handle,
        LoadContext,
    };
    use acacia_render::frame_target::FrameTargetKind;
    use acacia_render::{ViewKey, ViewShape, ViewTarget};

    use super::*;

    struct DelayedAsset;
    impl Resource for DelayedAsset {}
    impl Asset for DelayedAsset {
        const TYPE_NAME: &'static str = "DelayedAsset";
    }

    struct DelayedLoader;
    impl AssetLoader for DelayedLoader {
        type Asset = DelayedAsset;
        fn load(&self, _: &[u8], _: &mut LoadContext) -> Result<DelayedAsset, AssetError> {
            Ok(DelayedAsset)
        }
        fn extensions(&self) -> &[&str] {
            &["delayed"]
        }
    }

    struct SingleEntryCatalog {
        group: GroupDescriptor,
        entries: [CatalogEntry; 1],
    }

    impl SingleEntryCatalog {
        fn new(id: AssetId) -> Self {
            let group_id = GroupId(0);
            Self {
                group: GroupDescriptor {
                    id: group_id,
                    file: "delayed.group".into(),
                    compression: PackCompression::None,
                    always_loaded: false,
                },
                entries: [CatalogEntry {
                    asset_id: id,
                    type_name: DelayedAsset::TYPE_NAME.into(),
                    content_group: group_id,
                    offset: 0,
                    compressed_size: 1,
                    uncompressed_size: 1,
                    dependencies: Vec::new(),
                    keys: vec!["assets/delayed.delayed".into()],
                    labels: Vec::new(),
                }],
            }
        }
    }

    impl Catalog for SingleEntryCatalog {
        fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
            (self.entries[0].asset_id == id).then_some(&self.entries[0])
        }
        fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
            self.entries[0]
                .keys
                .iter()
                .any(|entry_key| entry_key == key)
                .then_some(&self.entries[0])
        }
        fn resolve_label(&self, _: &str) -> Vec<&CatalogEntry> {
            Vec::new()
        }
        fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
            (self.group.id == id).then_some(&self.group)
        }
        fn all_entries(&self) -> &[CatalogEntry] {
            &self.entries
        }
    }

    struct BlockingProvider {
        id: AssetId,
        started: mpsc::Sender<()>,
        resume: Mutex<mpsc::Receiver<()>>,
    }

    impl AssetProvider for BlockingProvider {
        fn can_serve(&self, _: &GroupDescriptor, entry: &CatalogEntry) -> bool {
            entry.asset_id == self.id
        }
        fn fetch(&self, _: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
            if entry.asset_id != self.id {
                return Err(AssetError::NotFound(entry.asset_id.to_string()));
            }
            let _ = self.started.send(());
            let _ = self
                .resume
                .lock()
                .expect("blocking provider lock poisoned")
                .recv_timeout(Duration::from_secs(5));
            Ok(vec![1])
        }
    }

    struct ReleaseOnDrop(Option<mpsc::Sender<()>>);
    impl Drop for ReleaseOnDrop {
        fn drop(&mut self) {
            if let Some(tx) = self.0.take() {
                let _ = tx.send(());
            }
        }
    }

    fn start_blocked_load(renderer: &mut ViewportRenderer) -> (Handle<DelayedAsset>, mpsc::Sender<()>) {
        let id = AssetId::new();
        let (started_tx, started_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel();
        let handle = {
            let mut server = renderer.app.world.resource_mut::<AssetServer>();
            server.register_loader(DelayedLoader);
            server.add_catalog(SingleEntryCatalog::new(id));
            server.add_provider(BlockingProvider {
                id,
                started: started_tx,
                resume: Mutex::new(resume_rx),
            });
            server.load::<DelayedAsset>(id)
        };
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("blocked asset load should start promptly");
        (handle, resume_tx)
    }

    #[test]
    fn convergence_and_capture_readiness_wait_for_in_flight_asset_loads() {
        let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
        let mut pool = acacia_gpu::TexturePool::new();
        let mut history = ViewHistoryStore::default();
        history.begin(
            ViewKey {
                camera: Some(renderer.camera),
                kind: None,
                target: ViewTarget::Frame(FrameTargetKind::EditorViewport),
            },
            ViewShape {
                render_size: (32, 32),
                output_size: (32, 32),
                renderer: None,
            },
            None,
            &mut pool,
        );
        renderer.app.world.insert_resource(history);

        assert!(renderer.capture_assets_ready().unwrap());
        assert!(!renderer.pipelines_need_frame());
        renderer.track_asset_convergence();
        assert!(!renderer.needs_more_convergence_frames());

        let (handle, resume_tx) = start_blocked_load(&mut renderer);
        let mut release = ReleaseOnDrop(Some(resume_tx));

        assert!(renderer.app.world.resource::<AssetServer>().has_loads_in_flight());
        assert!(
            !renderer
                .app
                .world
                .resource::<AssetServer>()
                .has_pending_import_refreshes()
        );
        assert!(!renderer.capture_assets_ready().unwrap());
        assert!(renderer.pipelines_need_frame());
        renderer.track_asset_convergence();
        assert!(
            !renderer.needs_more_convergence_frames(),
            "convergence invalidates only once the in-flight load finishes"
        );

        release.0.take().unwrap().send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while renderer.app.world.resource::<AssetServer>().has_loads_in_flight() {
            assert!(Instant::now() < deadline, "blocked load did not settle");
            renderer.app.world.resource::<AssetServer>().process_dependencies();
            std::thread::yield_now();
        }

        assert_eq!(handle.state(), AssetState::Loaded);
        assert!(renderer.capture_assets_ready().unwrap());
        assert!(!renderer.pipelines_need_frame());
        renderer.track_asset_convergence();
        assert!(
            renderer.needs_more_convergence_frames(),
            "landing an in-flight load must invalidate convergence for the next frame"
        );
    }

    #[test]
    fn capture_frame_waits_for_in_flight_asset_load_and_proceeds_once_it_lands() {
        let mut renderer = ViewportRenderer::new(16, 16);
        if !gpu_ready_or_skip(renderer.gpu_ready()) {
            return;
        }
        if renderer
            .app
            .world
            .get_resource::<acacia_render::AcaciaRenderer>()
            .is_none()
        {
            renderer.app.add_plugin(acacia_render::RenderCorePlugin);
            renderer
                .app
                .add_resource(acacia_render::engine::RhiRenderGraph::new(16, 16));
            renderer.app.add_resource(acacia_render::AcaciaRenderer::new());
            acacia_render::config::assemble_renderers(
                &mut renderer.app.world,
                &acacia_loader::RendererManifest::default(),
            )
            .unwrap();
            renderer
                .app
                .add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
        }
        let (handle, resume_tx) = start_blocked_load(&mut renderer);
        let frames_while_loading = Arc::new(AtomicUsize::new(0));
        let frames_after_load = Arc::new(AtomicUsize::new(0));
        let count_loading = Arc::clone(&frames_while_loading);
        let count_loaded = Arc::clone(&frames_after_load);
        let tracked_handle = handle.clone();
        let mut release = ReleaseOnDrop(Some(resume_tx));

        renderer
            .app
            .add_exclusive_system(acacia_ecs::Phase::Update, move |_world| match tracked_handle.state() {
                AssetState::Loading => {
                    let count = count_loading.fetch_add(1, Ordering::SeqCst) + 1;
                    if count == 2
                        && let Some(tx) = release.0.take()
                    {
                        let _ = tx.send(());
                    }
                }
                AssetState::Loaded => {
                    count_loaded.fetch_add(1, Ordering::SeqCst);
                }
                _ => {}
            });

        let pixels = renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .expect("capture should proceed once the in-flight load lands");

        assert_eq!(pixels.len(), 16 * 16 * 4);
        assert_eq!(handle.state(), AssetState::Loaded);
        assert!(
            frames_while_loading.load(Ordering::SeqCst) >= 2,
            "capture must keep rendering while the asset load is in flight"
        );
        assert!(
            frames_after_load.load(Ordering::SeqCst) >= 1,
            "capture must render at least one frame after the asset load lands"
        );
        assert!(renderer.capture_assets_ready().unwrap());
        assert!(!renderer.pipelines_need_frame());
    }
}
