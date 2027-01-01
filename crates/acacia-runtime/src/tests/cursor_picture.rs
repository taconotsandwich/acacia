use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_app::{App, MinimalPlugins};
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{Asset, AssetId, AssetRef, AssetState, TextureRef};
use acacia_ecs::{IntoSystemConfig, Phase, World, resource_changed};
use acacia_gpu::{RuntimeTextureRegistry, TextureFormat};
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat, ImageLoader, Texture};
use acacia_input::cursor::{CursorIcon, CursorMode, CursorRequest, CursorState, WindowCursorImage};
use acacia_input::engine::{
    InputState, apply_set_cursor, apply_set_cursor_icon, check_set_cursor, check_set_cursor_icon, clear_cursor_request,
    withdraw_cursor_picture,
};
use acacia_input::pointer::PointerCapabilities;
use acacia_input::{Input, InputPlugin};
use acacia_loader::{AssetServer, BinaryCatalog, Bytes, BytesLoader, CatalogEntry, GroupDescriptor, GroupId};
use acacia_rhi::GraphicsLimits;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use tracing_subscriber::layer::SubscriberExt;

use super::*;
use crate::{PlayerComposition, PlayerGraphics, PlayerOutput};

/// Capture every `WARN` event message and fields emitted while `action` runs.
fn capture_warnings(action: impl FnOnce()) -> Vec<String> {
    #[derive(Clone, Default)]
    struct Collector(Arc<Mutex<Vec<String>>>);

    struct Visitor(String);
    impl tracing::field::Visit for Visitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if !self.0.is_empty() {
                self.0.push(' ');
            }
            self.0.push_str(&format!("{}={value:?}", field.name()));
        }
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Collector {
        fn on_event(&self, event: &tracing::Event<'_>, _ctx: tracing_subscriber::layer::Context<'_, S>) {
            if *event.metadata().level() != tracing::Level::WARN {
                return;
            }
            let mut visitor = Visitor(String::new());
            event.record(&mut visitor);
            self.0.lock().unwrap().push(visitor.0);
        }
    }

    let collector = Collector::default();
    let subscriber = tracing_subscriber::Registry::default().with(collector.clone());
    acacia_tracing_test_support::with_subscriber(subscriber, action);
    collector.0.lock().unwrap().clone()
}

fn atex(width: u32, height: u32, format: ImageFormat, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = ATEX_MAGIC.to_vec();
    for value in [ATEX_VERSION, width, height, format.stable_id(), 1, pixels.len() as u32] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(pixels);
    bytes
}

fn custom_image_caps() -> PointerCapabilities {
    PointerCapabilities {
        icons: true,
        custom_images: true,
        ..PointerCapabilities::default()
    }
}

fn set_picture(world: &mut World, texture: TextureRef, hotspot: [f32; 2]) {
    let resolver_installed = world.resource::<CursorState>().has_picture_resolver();
    let checked = check_set_cursor(
        custom_image_caps(),
        resolver_installed,
        texture,
        hotspot,
        CursorMode::Auto,
    )
    .unwrap();
    let is_clear = checked.is_clear();
    apply_set_cursor(
        &mut world.resource_mut::<CursorState>(),
        PRIMARY_WINDOW_ID.value(),
        checked,
    );
    if is_clear && let Some(mut input) = world.get_resource_mut::<Input>() {
        clear_cursor_request(&mut input, PRIMARY_WINDOW_ID.value());
    }
}

fn set_shape(world: &mut World, icon: CursorIcon) {
    let checked = check_set_cursor_icon(custom_image_caps(), icon).unwrap();
    apply_set_cursor_icon(&mut world.resource_mut::<Input>(), PRIMARY_WINDOW_ID.value(), checked);
    withdraw_cursor_picture(&mut world.resource_mut::<CursorState>(), PRIMARY_WINDOW_ID.value());
}

fn app_with_cursor_resolver() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);
    server.register_loader(BytesLoader);
    app.add_resource(server);
    app.add_resource(InputState::new().into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(custom_image_caps());
    app.add_resource(RuntimeTextureRegistry::new());
    install_script_cursor_resolver(&mut app);
    app
}

fn catalog_with_dependency(texture_id: AssetId, dep_id: AssetId) -> BinaryCatalog {
    let group = GroupDescriptor {
        id: GroupId(0),
        file: "cursor-fixture".into(),
        compression: acacia_core::PackCompression::None,
        always_loaded: false,
    };
    let entries = [
        CatalogEntry {
            asset_id: texture_id,
            type_name: Texture::TYPE_NAME.into(),
            content_group: group.id,
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: vec![dep_id],
            keys: vec!["project://assets/cursor.atex".into()],
            labels: Vec::new(),
        },
        CatalogEntry {
            asset_id: dep_id,
            type_name: Bytes::TYPE_NAME.into(),
            content_group: group.id,
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: Vec::new(),
            keys: vec!["project://assets/dep.bytes".into()],
            labels: Vec::new(),
        },
    ];
    BinaryCatalog::from_bytes(&BinaryCatalog::encode(&entries, &[group]).unwrap()).unwrap()
}

#[test]
fn a_loading_asset_keeps_the_previous_cursor_and_shows_once_loaded() {
    let mut app = app_with_cursor_resolver();
    let texture_id = AssetId::new();
    let dep_id = AssetId::new();
    let pixels: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(catalog_with_dependency(texture_id, dep_id));
        let dep = server.load_from_bytes::<Bytes>(dep_id, b"done");
        assert_eq!(dep.state(), AssetState::Loaded);
        let handle = server.load_from_bytes::<Texture>(texture_id, &atex(2, 2, ImageFormat::Rgba8, &pixels));
        assert_eq!(handle.state(), AssetState::Loading);
    }

    set_shape(&mut app.world, CursorIcon::Crosshair);
    app.run_once();
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .map(|state| (state.icon, state.image.clone())),
        Some((CursorIcon::Crosshair, None))
    );

    let texture_ref = TextureRef::from(AssetRef::<Texture>::new(texture_id));
    set_picture(&mut app.world, texture_ref, [1.0, 1.0]);
    app.update();
    assert!(
        app.world.resource::<CursorState>().is_picture_pending(),
        "still loading: must retry next frame"
    );
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .map(|state| (state.icon, state.image.clone())),
        Some((CursorIcon::Crosshair, None)),
        "the cursor shown before stays while the asset loads"
    );
    assert_eq!(
        app.world
            .get_resource::<ScriptCursorPictureState>()
            .and_then(|state| state.held_asset.as_ref().map(|(id, _)| *id)),
        Some(texture_id),
        "the resolver keeps the asset handle resident while the slot holds the ref"
    );

    // Complete pending dependency resolution so the texture transitions to Loaded.
    {
        let server = app.world.resource::<AssetServer>();
        server.process_dependencies();
        assert_eq!(
            server.get_handle::<Texture>(texture_id).unwrap().state(),
            AssetState::Loaded
        );
    }

    app.update();
    assert!(!app.world.resource::<CursorState>().is_picture_pending());
    let expected = WindowCursorImage::new(pixels.into(), 2, 2, [1, 1]).unwrap();
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .map(|state| (state.icon, state.image.clone())),
        Some((CursorIcon::Default, Some(expected)))
    );
    assert_eq!(
        app.world
            .get_resource::<ScriptCursorPictureState>()
            .and_then(|state| state.held_asset.as_ref().map(|(id, _)| *id)),
        Some(texture_id),
        "the resolver keeps the asset handle for as long as the slot holds the reference"
    );

    set_picture(&mut app.world, TextureRef::nil(), [0.0, 0.0]);
    app.update();
    assert_eq!(
        app.world
            .get_resource::<ScriptCursorPictureState>()
            .and_then(|state| state.held_asset.as_ref().map(|(id, _)| *id)),
        None,
        "clearing the slot releases the held asset handle"
    );
}

#[test]
fn a_failed_or_invalid_texture_restores_the_default_cursor_and_warns_once() {
    let mut app = app_with_cursor_resolver();
    let failed_id = AssetId::new();
    let wrong_id = AssetId::new();
    let _handles = {
        let server = app.world.resource::<AssetServer>();
        (
            server.load_from_bytes::<Texture>(failed_id, b"not an image"),
            server.load_from_bytes::<Bytes>(wrong_id, b"bytes"),
        )
    };
    let (dead_ref, bad_format_ref, oversized_ref) = {
        let mut registry = app.world.resource_mut::<RuntimeTextureRegistry>();
        let dead = registry
            .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
            .unwrap();
        assert!(registry.destroy(dead));
        let bad_format = registry
            .create(2, 2, TextureFormat::R8Unorm, &GraphicsLimits::default())
            .unwrap();
        let oversized = registry
            .create(257, 1, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
            .unwrap();
        (
            texture_ref_from_parts(TextureRefParts::RuntimeTexture(dead.value())),
            texture_ref_from_parts(TextureRefParts::RuntimeTexture(bad_format.value())),
            texture_ref_from_parts(TextureRefParts::RuntimeTexture(oversized.value())),
        )
    };
    let failed_ref = TextureRef::from(AssetRef::<Texture>::new(failed_id));
    let wrong_ref = TextureRef::from(AssetRef::<Texture>::new(wrong_id));

    app.run_once();

    for (label, bad_ref, reason_fragment) in [
        ("failed asset", failed_ref, "Failed"),
        ("wrong type", wrong_ref, "not a"),
        ("dead runtime", dead_ref, "no live texture"),
        ("bad format", bad_format_ref, "not RGBA8"),
        ("oversized", oversized_ref, "outside 1..=256"),
    ] {
        set_shape(&mut app.world, CursorIcon::Pointer);
        app.update();
        assert_eq!(
            app.world
                .resource::<CursorState>()
                .window_appearance(PRIMARY_WINDOW_ID.value())
                .map(|state| state.icon),
            Some(CursorIcon::Pointer),
            "{label}: precondition"
        );

        let warnings = capture_warnings(|| {
            set_picture(&mut app.world, bad_ref, [0.0, 0.0]);
            app.update();
            // Idle frame after failure must not warn again.
            app.update();
            // Setting the exact same bad reference again must not warn a second time.
            set_picture(&mut app.world, bad_ref, [0.0, 0.0]);
            app.update();
        });

        assert_eq!(
            app.world
                .resource::<CursorState>()
                .window_appearance(PRIMARY_WINDOW_ID.value())
                .map(|state| (state.icon, state.image.clone())),
            Some((CursorIcon::Default, None)),
            "{label}: must fall back to the default cursor"
        );
        assert_eq!(
            warnings.len(),
            1,
            "{label}: expected exactly one warning, got {warnings:?}"
        );
        assert!(
            warnings[0].contains(reason_fragment),
            "{label}: warning must name the reason ({reason_fragment}): {}",
            warnings[0]
        );
        assert!(
            warnings[0].contains("texture="),
            "{label}: warning must name the texture: {}",
            warnings[0]
        );
    }
}

#[test]
fn a_later_edit_to_a_runtime_texture_does_not_change_a_cursor_already_set() {
    let mut app = app_with_cursor_resolver();
    let initial = [10u8; 16];
    let edited = [99u8; 16];
    let handle = {
        let mut registry = app.world.resource_mut::<RuntimeTextureRegistry>();
        let handle = registry
            .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
            .unwrap();
        assert!(registry.set_pixels(handle, &initial));
        handle
    };
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()));

    set_picture(&mut app.world, texture, [0.0, 0.0]);
    app.run_once();

    let first_image = WindowCursorImage::new(initial.into(), 2, 2, [0, 0]).unwrap();
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .and_then(|state| state.image.clone()),
        Some(first_image.clone())
    );

    // Mutate the runtime texture pixels without calling set_cursor again.
    assert!(
        app.world
            .resource_mut::<RuntimeTextureRegistry>()
            .set_pixels(handle, &edited)
    );
    app.update();
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .and_then(|state| state.image.clone()),
        Some(first_image),
        "a later edit must not reach a cursor already set"
    );

    // Calling set_cursor again snapshots the edited pixels.
    set_picture(&mut app.world, texture, [0.0, 0.0]);
    app.update();
    let second_image = WindowCursorImage::new(edited.into(), 2, 2, [0, 0]).unwrap();
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .and_then(|state| state.image.clone()),
        Some(second_image)
    );
}

#[test]
fn a_runtime_texture_destroyed_before_the_next_frame_gives_default_cursor_and_warns_once() {
    let mut app = app_with_cursor_resolver();
    let handle = {
        let mut registry = app.world.resource_mut::<RuntimeTextureRegistry>();
        let handle = registry
            .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
            .unwrap();
        assert!(registry.set_pixels(handle, &[55u8; 16]));
        handle
    };
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()));

    set_shape(&mut app.world, CursorIcon::Crosshair);
    app.run_once();
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .map(|state| state.icon),
        Some(CursorIcon::Crosshair)
    );

    let warnings = capture_warnings(|| {
        set_picture(&mut app.world, texture, [0.0, 0.0]);
        assert!(app.world.resource_mut::<RuntimeTextureRegistry>().destroy(handle));
        app.update();
    });

    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .map(|state| (state.icon, state.image.clone())),
        Some((CursorIcon::Default, None)),
        "destroying the runtime texture before the next frame starts gives the default cursor"
    );
    assert_eq!(warnings.len(), 1, "expected one warning, got {warnings:?}");
    assert!(warnings[0].contains("no live texture"), "{}", warnings[0]);
}

#[test]
fn a_runtime_texture_edited_before_the_next_frame_reaches_the_cursor() {
    let mut app = app_with_cursor_resolver();
    let initial = [10u8; 16];
    let edited_same_frame = [77u8; 16];
    let handle = {
        let mut registry = app.world.resource_mut::<RuntimeTextureRegistry>();
        let handle = registry
            .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
            .unwrap();
        assert!(registry.set_pixels(handle, &initial));
        handle
    };
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()));

    app.run_once();
    set_picture(&mut app.world, texture, [1.0, 0.0]);
    assert!(
        app.world
            .resource_mut::<RuntimeTextureRegistry>()
            .set_pixels(handle, &edited_same_frame)
    );
    app.update();

    let expected = WindowCursorImage::new(edited_same_frame.into(), 2, 2, [1, 0]).unwrap();
    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .and_then(|state| state.image.clone()),
        Some(expected),
        "edits made before the next frame starts reach the cursor"
    );
}

#[test]
fn an_idle_frame_leaves_cursor_state_and_input_change_stamps_alone() {
    let cursor_changes = Arc::new(AtomicUsize::new(0));
    let input_changes = Arc::new(AtomicUsize::new(0));

    let mut app = App::new();
    app.add_resource(InputState::new().into_input());
    app.add_resource(CursorState::new());
    app.add_resource(RuntimeTextureRegistry::new());
    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);
    server.register_loader(BytesLoader);
    app.add_resource(server);
    install_script_cursor_resolver(&mut app);

    let cursor_counter = Arc::clone(&cursor_changes);
    app.schedule.add_system_config(
        Phase::Update,
        (move || {
            cursor_counter.fetch_add(1, Ordering::Relaxed);
        })
        .run_if(resource_changed::<CursorState>()),
    );
    let input_counter = Arc::clone(&input_changes);
    app.schedule.add_system_config(
        Phase::Update,
        (move || {
            input_counter.fetch_add(1, Ordering::Relaxed);
        })
        .run_if(resource_changed::<Input>()),
    );

    // First frame observes initial resource insertion.
    app.run_once();
    assert_eq!(cursor_changes.load(Ordering::Relaxed), 1);
    assert_eq!(input_changes.load(Ordering::Relaxed), 1);

    // Idle frame with nil cursor: neither stamp advances.
    app.update();
    assert_eq!(cursor_changes.load(Ordering::Relaxed), 1);
    assert_eq!(input_changes.load(Ordering::Relaxed), 1);

    // Resolve a runtime texture, then verify an idle frame leaves both stamps alone.
    let handle = app
        .world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    set_picture(
        &mut app.world,
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value())),
        [0.0, 0.0],
    );
    app.update();
    let after_runtime = (
        cursor_changes.load(Ordering::Relaxed),
        input_changes.load(Ordering::Relaxed),
    );
    assert!(after_runtime.0 > 1 && after_runtime.1 > 1);
    app.update();
    assert_eq!(
        (
            cursor_changes.load(Ordering::Relaxed),
            input_changes.load(Ordering::Relaxed),
        ),
        after_runtime,
        "idle frame after runtime texture must not mark CursorState or Input changed"
    );

    // Resolve a loaded asset texture, then verify an idle frame leaves both stamps alone.
    let asset_id = AssetId::new();
    let _loaded = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(asset_id, &atex(2, 2, ImageFormat::Rgba8, &[255; 16]));
    set_picture(
        &mut app.world,
        TextureRef::from(AssetRef::<Texture>::new(asset_id)),
        [0.0, 0.0],
    );
    app.update();
    let after_asset = (
        cursor_changes.load(Ordering::Relaxed),
        input_changes.load(Ordering::Relaxed),
    );
    app.update();
    assert_eq!(
        (
            cursor_changes.load(Ordering::Relaxed),
            input_changes.load(Ordering::Relaxed),
        ),
        after_asset,
        "idle frame after loaded asset must not mark CursorState or Input changed"
    );

    // A still-loading asset must not mark CursorState or Input changed while waiting.
    let loading_id = AssetId::new();
    let dep_id = AssetId::new();
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(catalog_with_dependency(loading_id, dep_id));
        let _dep = server.load_from_bytes::<Bytes>(dep_id, b"done");
        let _handle = server.load_from_bytes::<Texture>(loading_id, &atex(2, 2, ImageFormat::Rgba8, &[1; 16]));
    }
    set_picture(
        &mut app.world,
        TextureRef::from(AssetRef::<Texture>::new(loading_id)),
        [0.0, 0.0],
    );
    app.update();
    let while_loading = (
        cursor_changes.load(Ordering::Relaxed),
        input_changes.load(Ordering::Relaxed),
    );
    app.update();
    assert_eq!(
        (
            cursor_changes.load(Ordering::Relaxed),
            input_changes.load(Ordering::Relaxed),
        ),
        while_loading,
        "waiting on a loading asset must not mark CursorState or Input changed"
    );
}

#[test]
fn a_shape_set_before_a_loading_asset_finishes_withdraws_the_picture() {
    let mut app = app_with_cursor_resolver();
    let texture_id = AssetId::new();
    let dep_id = AssetId::new();
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(catalog_with_dependency(texture_id, dep_id));
        let _dep = server.load_from_bytes::<Bytes>(dep_id, b"done");
        let handle = server.load_from_bytes::<Texture>(texture_id, &atex(2, 2, ImageFormat::Rgba8, &[200; 16]));
        assert_eq!(handle.state(), AssetState::Loading);
    }

    set_picture(
        &mut app.world,
        TextureRef::from(AssetRef::<Texture>::new(texture_id)),
        [0.0, 0.0],
    );
    app.run_once();
    assert!(app.world.resource::<CursorState>().is_picture_pending());
    assert_eq!(
        app.world
            .get_resource::<ScriptCursorPictureState>()
            .and_then(|state| state.held_asset.as_ref().map(|(id, _)| *id)),
        Some(texture_id),
        "the resolver held the loading asset before withdrawal"
    );

    set_shape(&mut app.world, CursorIcon::Grab);
    app.world.resource::<AssetServer>().process_dependencies();
    app.update();

    assert_eq!(
        app.world
            .resource::<CursorState>()
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .map(|state| (state.icon, state.image.clone())),
        Some((CursorIcon::Grab, None)),
        "the shape set later withdrew the unresolved picture"
    );
    assert_eq!(
        app.world
            .get_resource::<ScriptCursorPictureState>()
            .and_then(|state| state.held_asset.as_ref().map(|(id, _)| *id)),
        None,
        "withdrawing the picture released the held asset handle"
    );
}

#[test]
fn player_composition_resolves_a_script_cursor_picture_within_the_frame() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let composition = PlayerComposition::new(
        vec![
            "acacia-input".to_owned(),
            "acacia-window".to_owned(),
            "acacia-rendering".to_owned(),
        ],
        Default::default(),
        PlayerOutput::Headless,
    );
    composition.add_plugins(&mut app, PlayerGraphics::Open).unwrap();
    app.world.resource_mut::<PointerCapabilities>().custom_images = true;

    let pixels = [42u8; 16];
    let asset_id = AssetId::new();
    let _loaded = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(asset_id, &atex(2, 2, ImageFormat::Rgba8, &pixels));
    let texture = TextureRef::from(AssetRef::<Texture>::new(asset_id));
    let resolver_installed = app.world.resource::<CursorState>().has_picture_resolver();
    assert!(resolver_installed);
    let checked = check_set_cursor(
        custom_image_caps(),
        resolver_installed,
        texture,
        [1.0, 0.0],
        CursorMode::Auto,
    )
    .unwrap();
    apply_set_cursor(
        &mut app.world.resource_mut::<CursorState>(),
        PRIMARY_WINDOW_ID.value(),
        checked,
    );

    app.run_once();

    let expected = WindowCursorImage::new(pixels.into(), 2, 2, [1, 0]).unwrap();
    assert_eq!(
        app.world.resource::<WindowState>().cursor_image,
        Some(expected),
        "PlayerComposition (shared by player and editor Play) resolves the picture before input_poll"
    );
    let input = app.world.resource::<Input>();
    assert!(matches!(
        InputState::of(&input).script_cursor_request(PRIMARY_WINDOW_ID.value()),
        Some(CursorRequest::Image { .. })
    ));
}

#[cfg(any(feature = "scripting", feature = "scripting-rs"))]
#[test]
fn player_composition_without_rendering_refuses_custom_cursor_pictures() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let composition = PlayerComposition::new(
        vec!["acacia-input".to_owned(), "acacia-window".to_owned()],
        Default::default(),
        PlayerOutput::Headless,
    );
    composition.add_plugins(&mut app, PlayerGraphics::Open).unwrap();
    app.world.resource_mut::<PointerCapabilities>().custom_images = true;

    let runtime_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(7));
    let resolver_installed = app.world.resource::<CursorState>().has_picture_resolver();
    assert!(!resolver_installed);
    assert_eq!(
        check_set_cursor(
            custom_image_caps(),
            resolver_installed,
            runtime_ref,
            [0.0, 0.0],
            CursorMode::Auto,
        ),
        Err(acacia_input::cursor::CursorError::RenderingUnavailable)
    );

    let runtime = acacia_scripting_core::types::FfiTextureRef::from(runtime_ref);
    let empty = acacia_scripting_core::types::FfiTextureRef::from(TextureRef::nil());
    acacia_scripting_core::ffi::world_ptr::enter_world(&mut app.world, |_| {
        assert_eq!(
            acacia_input_ffi::acacia_cursor_set(Some(&runtime), 0.0, 0.0, 0),
            acacia_scripting_core::StatusCode::Unsupported,
            "without acacia-rendering, custom cursor pictures must be refused as Unsupported"
        );
        assert!(
            acacia_scripting_core::error_buffer::peek_last_error().contains("acacia-rendering"),
            "{}",
            acacia_scripting_core::error_buffer::peek_last_error()
        );
        assert_eq!(
            acacia_input_ffi::acacia_cursor_set(Some(&empty), 0.0, 0.0, 0),
            acacia_scripting_core::StatusCode::Ok,
            "clearing back to the OS default cursor still works without acacia-rendering"
        );
    })
    .expect("no world is bound");
}
