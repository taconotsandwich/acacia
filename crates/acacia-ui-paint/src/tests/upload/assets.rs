use acacia_core::engine::EntityBits;
use std::cell::RefCell;
use std::collections::HashMap;

use acacia_core::{Asset, AssetId};
use acacia_image::Texture;
use acacia_loader::{AssetError, AssetLoader, AssetServer, DevelopmentCatalog, LoadContext};

use super::{ResolvedUIImage, UIDrawList, UIImageSource, image_batch, ui_image_sources_into};
use crate::upload::assets::{ResolverOutcome, WrongTypeUIImageWarnings, resolve_catalog_sources_with};

#[derive(Clone, Debug, Default)]
struct WarningRecord {
    message: String,
    fields: HashMap<String, String>,
}

thread_local! {
    static WARNINGS: RefCell<Vec<WarningRecord>> = const { RefCell::new(Vec::new()) };
}

struct WarnCapture;

impl tracing::Subscriber for WarnCapture {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if *event.metadata().level() != tracing::Level::WARN {
            return;
        }
        struct Visitor(WarningRecord);
        impl tracing::field::Visit for Visitor {
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                self.0.fields.insert(field.name().to_owned(), value.to_owned());
            }

            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                let formatted = format!("{value:?}");
                if field.name() == "message" {
                    self.0.message = formatted;
                } else {
                    self.0.fields.insert(field.name().to_owned(), formatted);
                }
            }
        }
        let mut visitor = Visitor(WarningRecord::default());
        event.record(&mut visitor);
        WARNINGS.with_borrow_mut(|warnings| warnings.push(visitor.0));
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

fn capture_warnings(run: impl FnOnce()) -> Vec<WarningRecord> {
    WARNINGS.with_borrow_mut(Vec::clear);
    acacia_tracing_test_support::with_subscriber(WarnCapture, run);
    WARNINGS.with_borrow_mut(std::mem::take)
}

#[derive(Debug)]
struct DummyAudioClip;

impl acacia_core::Resource for DummyAudioClip {}

impl Asset for DummyAudioClip {
    const TYPE_NAME: &'static str = "acacia.audio.clip";
}

struct DummyAudioClipLoader;

impl AssetLoader for DummyAudioClipLoader {
    type Asset = DummyAudioClip;

    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        Ok(DummyAudioClip)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciaaudio"]
    }
}

#[derive(Debug)]
struct DummySprite;

impl acacia_core::Resource for DummySprite {}

impl Asset for DummySprite {
    const TYPE_NAME: &'static str = "acacia.render2d.sprite";
}

struct FailingSpriteLoader;

impl AssetLoader for FailingSpriteLoader {
    type Asset = DummySprite;

    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        Err(AssetError::Deserialize("corrupt sprite payload".to_owned()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn atex_1x1_rgba() -> Vec<u8> {
    let mut bytes = b"ATEX".to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
        1,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        4,
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&[255, 255, 255, 255]);
    bytes
}

#[test]
fn wrong_type_catalog_id_warns_with_source_id_found_and_accepted_types() {
    let wrong_id = AssetId::new();
    let mut server = AssetServer::new();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(wrong_id, DummyAudioClip::TYPE_NAME, "sfx/click.acaciaaudio", None);
    server.add_catalog(catalog);

    let sources = [UIImageSource::Id(wrong_id)];
    let mut resolved = HashMap::new();
    let mut warnings_state = WrongTypeUIImageWarnings::default();

    let warnings = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });

    assert!(resolved.is_empty());
    assert!(server.get_handle::<Texture>(wrong_id).is_none());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let record = &warnings[0];
    assert_eq!(
        record.fields.get("asset_id").map(String::as_str),
        Some(wrong_id.to_string().as_str())
    );
    assert_eq!(
        record.fields.get("found_type").map(String::as_str),
        Some(DummyAudioClip::TYPE_NAME)
    );
    assert_eq!(
        record.fields.get("source").map(String::as_str),
        Some(format!("{:?}", UIImageSource::Id(wrong_id)).as_str()),
        "{record:?}"
    );
    assert!(
        record
            .fields
            .get("accepted_types")
            .is_some_and(|accepted| accepted.contains(Texture::TYPE_NAME)),
        "{record:?}"
    );
    assert!(record.message.contains(&wrong_id.to_string()), "{record:?}");
    assert!(record.message.contains(DummyAudioClip::TYPE_NAME), "{record:?}");
    assert!(record.message.contains(Texture::TYPE_NAME), "{record:?}");
}

#[test]
fn wrong_type_resident_anonymous_asset_warns_without_catalog_entry() {
    let anonymous_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(DummyAudioClipLoader);
    let _clip = server.load_from_bytes::<DummyAudioClip>(anonymous_id, b"");
    assert_eq!(server.type_name_for_id(anonymous_id), None);
    assert_eq!(
        server.resident_type_name(anonymous_id).as_deref(),
        Some(DummyAudioClip::TYPE_NAME)
    );

    let sources = [UIImageSource::Id(anonymous_id)];
    let mut resolved = HashMap::new();
    let mut warnings_state = WrongTypeUIImageWarnings::default();

    let warnings = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });

    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(
        warnings[0].fields.get("found_type").map(String::as_str),
        Some(DummyAudioClip::TYPE_NAME)
    );
}

#[test]
fn wrong_type_key_and_mask_sources_warn() {
    let mesh_id = AssetId::new();
    let mask_id = AssetId::new();
    let mut server = AssetServer::new();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(mesh_id, "acacia.mesh", "meshes/cube.amesh", Some("meshes/cube.glb"));
    catalog.register(
        mask_id,
        "acacia.audio.clip",
        "masks/wrong.acaciaaudio",
        Some("masks/wrong.wav"),
    );
    server.add_catalog(catalog);

    let mut draw_list = UIDrawList::new();
    draw_list.batches = vec![image_batch("meshes/cube.glb", 0, 1)];
    let layer = draw_list.layers.open(crate::UILayerId::ROOT, 1, 0.0);
    draw_list.layers.set_chain(
        layer,
        vec![crate::UIEffect::Mask {
            source: crate::UIMaskSource::Image(UIImageSource::Key("masks/wrong.wav".to_owned())),
            mode: crate::UIMaskMode::Alpha,
        }],
    );
    let mut sources = Vec::new();
    let mut seen = std::collections::HashSet::new();
    ui_image_sources_into(&draw_list, &mut sources, &mut seen);

    let mut resolved = HashMap::new();
    let mut warnings_state = WrongTypeUIImageWarnings::default();
    let warnings = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });

    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings
            .iter()
            .any(|w| w.message.contains("meshes/cube.glb") && w.message.contains("acacia.mesh")),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.message.contains("masks/wrong.wav") && w.message.contains("acacia.audio.clip")),
        "{warnings:?}"
    );
}

#[test]
fn wrong_type_warning_deduplicates_across_frames_and_prunes_when_removed() {
    let wrong_id = AssetId::new();
    let mut server = AssetServer::new();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(wrong_id, DummyAudioClip::TYPE_NAME, "sfx/click.acaciaaudio", None);
    server.add_catalog(catalog);

    let sources = [UIImageSource::Id(wrong_id)];
    let mut resolved = HashMap::new();
    let mut warnings_state = WrongTypeUIImageWarnings::default();

    let frame1 = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });
    assert_eq!(frame1.len(), 1);

    let frame2 = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });
    assert!(
        frame2.is_empty(),
        "same source across frames should deduplicate: {frame2:?}"
    );

    let frame3_removed = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &[],
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });
    assert!(frame3_removed.is_empty());

    let frame4_rereferenced = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });
    assert_eq!(
        frame4_rereferenced.len(),
        1,
        "re-referencing after pruning should warn again"
    );

    warnings_state.clear();
    let after_clear = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, _| None,
            &mut resolved,
        );
    });
    assert_eq!(
        after_clear.len(),
        1,
        "clearing on empty draw list should prune tracked warnings"
    );
}

#[test]
fn claimed_pending_and_failed_sprite_emits_no_wrong_type_warning() {
    let sprite_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(FailingSpriteLoader);
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(sprite_id, DummySprite::TYPE_NAME, "sprites/hero.acaciadata", None);
    server.add_catalog(catalog);

    let sources = [UIImageSource::Id(sprite_id)];
    let mut resolved = HashMap::new();
    let mut warnings_state = WrongTypeUIImageWarnings::default();

    let pending_warnings = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, id| {
                if id == Some(sprite_id) {
                    ResolverOutcome::ClaimedPending
                } else {
                    ResolverOutcome::Unclaimed
                }
            },
            |_, _, _, _| None,
            &mut resolved,
        );
    });
    assert!(pending_warnings.is_empty(), "{pending_warnings:?}");
    assert!(resolved.is_empty());
    assert!(server.get_handle::<Texture>(sprite_id).is_none());

    let failed_handle = server.load_from_bytes::<DummySprite>(sprite_id, b"bad");
    assert!(acacia_loader::engine::handle_error(&failed_handle).is_some());

    let failed_warnings = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, id| {
                if id == Some(sprite_id) {
                    ResolverOutcome::ClaimedPending
                } else {
                    ResolverOutcome::Unclaimed
                }
            },
            |_, _, _, _| None,
            &mut resolved,
        );
    });
    assert!(failed_warnings.is_empty(), "{failed_warnings:?}");
    assert!(acacia_loader::engine::handle_error(&failed_handle).is_some());
    assert!(server.get_handle::<Texture>(sprite_id).is_none());
}

#[test]
fn valid_texture_unknown_id_and_dynamic_source_emit_no_wrong_type_warning() {
    let texture_id = AssetId::new();
    let unknown_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(acacia_image::ImageLoader);
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(texture_id, Texture::TYPE_NAME, "ui/icon.atex", Some("ui/icon.png"));
    server.add_catalog(catalog);
    let _loaded = server.load_from_bytes::<Texture>(texture_id, &atex_1x1_rgba());

    let dynamic = UIImageSource::Dynamic(crate::UIDynamicSourceId::new(
        acacia_core::engine::window_id_from_raw(1),
        acacia_core::Entity::new(2, 1),
    ));
    let sources = [UIImageSource::Id(texture_id), UIImageSource::Id(unknown_id), dynamic];
    let mut resolved = HashMap::new();
    let mut warnings_state = WrongTypeUIImageWarnings::default();

    let warnings = capture_warnings(|| {
        resolve_catalog_sources_with(
            &mut (),
            Some(&server),
            &sources,
            &mut warnings_state,
            |_, _, _| ResolverOutcome::Unclaimed,
            |_, _, _, image| {
                Some(ResolvedUIImage {
                    uv_min: [0.0, 0.0],
                    uv_max: [1.0, 1.0],
                    size_px: [image.width() as f32, image.height() as f32],
                })
            },
            &mut resolved,
        );
    });

    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(resolved.contains_key(&UIImageSource::Id(texture_id)));
}
