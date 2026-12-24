//! What assembly logs of a registration made after it.

use std::cell::RefCell;

use super::*;

thread_local! {
    static ERRORS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Keeps the message of every error logged on this thread.
struct Errors;

impl tracing::Subscriber for Errors {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        if *event.metadata().level() == tracing::Level::ERROR {
            let mut message = Message(String::new());
            event.record(&mut message);
            ERRORS.with_borrow_mut(|errors| errors.push(message.0));
        }
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// The errors `run` logs.
fn logged(run: impl FnOnce()) -> Vec<String> {
    ERRORS.with_borrow_mut(Vec::clear);
    tracing::subscriber::with_default(Errors, run);
    ERRORS.with_borrow_mut(std::mem::take)
}

fn late(id: &str) -> String {
    RenderConfigError::RegisteredAfterAssembly { id: id.to_owned() }.to_string()
}

fn insert_late(_pipeline: &mut AcaciaRenderer) {}

fn apply_late(_world: &mut World, _config: &AcaciaRendererConfig) {}

#[test]
fn a_registration_after_assembly_is_logged_with_its_id() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let before = logged(|| {
        RenderFeatureConstructorRegistry::ensure_in(&mut world).register(
            RenderFeatureDescriptor::new("acacia::early", "EarlyFeatureAsset"),
            |_| Ok(presence("early")),
        );
    });
    assert!(
        before.is_empty(),
        "a registration before assembly is expected, got {before:?}"
    );

    let errors = logged(|| {
        assemble_renderers(&mut world, &RendererManifest::default()).unwrap();
        RenderFeatureConstructorRegistry::ensure_in(&mut world)
            .register(RenderFeatureDescriptor::new("acacia::late", "LateFeatureAsset"), |_| {
                Ok(presence("late"))
            });
        let mut renderers = world.resource_mut::<CameraRenderers>();
        renderers.register_kind_initializer(CameraSourceKind::Camera3D, insert_late);
        renderers.insert_kind(CameraSourceKind::Camera2D, AcaciaRenderer::new());
        renderers.register_kind_settings(CameraSourceKind::Camera2D, apply_late);
        renderers.register_baseline_hook(insert_late);
    });

    assert_eq!(
        errors,
        [
            late("acacia::late"),
            late("Camera3D"),
            late("Camera2D"),
            late("Camera2D"),
            late("baseline_hook")
        ]
    );
}

#[test]
fn a_kind_inserted_after_assembly_is_composed_by_the_next_assembly() {
    let sprites = baked("sprites-2d", "AcaciaRenderer2DAsset", &["acacia::sprites"]);
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(presence_registry(&["acacia::sprites"]));
    assemble_renderers(&mut world, &RendererManifest::default()).unwrap();
    let mut chain = AcaciaRenderer::new();
    chain.add_feature(presence("acacia::sprites"));
    logged(|| {
        world
            .resource_mut::<CameraRenderers>()
            .insert_kind(CameraSourceKind::Camera2D, chain);
    });

    let manifest = manifest(&[&sprites], None, Some(&sprites));
    let first = assemble_renderers(&mut world, &manifest).unwrap();
    let second = assemble_renderers(&mut world, &manifest).unwrap();

    assert_eq!(first, second);
    let renderers = world.resource::<CameraRenderers>();
    assert_eq!(
        ids(renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap()),
        [("acacia::sprites", true)]
    );
    assert!(world.resource::<AcaciaRenderer>().feature_info().is_empty());
}
