use std::sync::{Arc, Mutex};

use acacia_app::{App, MinimalPlugins};
use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_gpu::{RuntimeTextureRegistry, TextureFormat};
use acacia_loader::AssetServer;
use acacia_rhi::GraphicsLimits;
use acacia_window::engine::set_window_icon;
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowIconImage, WindowState, Windows};
use tracing_subscriber::layer::SubscriberExt;

use super::*;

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

fn app_with_window_icon_resolver() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(AssetServer::new());
    app.add_resource(RuntimeTextureRegistry::new());
    let state = WindowState::default();
    app.add_resource(Windows::from_primary(state.clone()));
    app.add_resource(state);
    app.add_resource(WindowCommands::default());
    install_script_window_icon_resolver(&mut app);
    app
}

#[test]
fn runtime_texture_resolves_to_set_icon_command_and_nil_resets() {
    let mut app = app_with_window_icon_resolver();
    let pixels = vec![10u8, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255];
    let handle = {
        let mut registry = app.world.resource_mut::<RuntimeTextureRegistry>();
        let handle = registry
            .create(2, 2, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
            .expect("create runtime texture");
        registry.set_pixels(handle, &pixels).unwrap();
        handle.value()
    };
    let tex = texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle));
    set_window_icon(&mut app.world, PRIMARY_WINDOW_ID, tex).unwrap();

    app.run_once();

    assert_eq!(
        app.world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetIcon {
            id: PRIMARY_WINDOW_ID,
            icon: Some(WindowIconImage::new(pixels.into(), 2, 2).unwrap()),
        }]
    );
    assert!(!app.world.resource::<WindowIcons>().has_pending());

    app.world.resource_mut::<WindowCommands>().queue.clear();
    set_window_icon(&mut app.world, PRIMARY_WINDOW_ID, TextureRef::nil()).unwrap();
    assert_eq!(
        app.world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetIcon {
            id: PRIMARY_WINDOW_ID,
            icon: None,
        }]
    );
}

#[test]
fn missing_runtime_texture_warns_once_and_falls_back_to_default_icon() {
    let mut app = app_with_window_icon_resolver();
    let bad = texture_ref_from_parts(TextureRefParts::RuntimeTexture(9999));
    set_window_icon(&mut app.world, PRIMARY_WINDOW_ID, bad).unwrap();

    let logs = capture_warnings(|| app.run_once());
    assert_eq!(logs.iter().filter(|entry| entry.contains("window icon")).count(), 1);
    assert_eq!(
        app.world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetIcon {
            id: PRIMARY_WINDOW_ID,
            icon: None,
        }]
    );

    // Requesting the same bad texture again does not warn a second time.
    app.world.resource_mut::<WindowCommands>().queue.clear();
    set_window_icon(&mut app.world, PRIMARY_WINDOW_ID, bad).unwrap();
    let logs_again = capture_warnings(|| app.run_once());
    assert_eq!(
        logs_again.iter().filter(|entry| entry.contains("window icon")).count(),
        0
    );
}
