use std::collections::BTreeMap;

use acacia_ecs::{IncludeInactive, Name, World};
use acacia_runtime::AppBootInfo;
use acacia_script_host::reference::NodeId;
#[cfg(any(test, feature = "managed"))]
use acacia_test::TestDescriptor;
use acacia_test::{FailureKind, TestFailure, TestOptions, TestPresentation};

pub(crate) fn managed_host_loaded(world: &World) -> bool {
    #[cfg(feature = "managed")]
    {
        acacia_runtime::managed_test_host_loaded(world)
    }
    #[cfg(not(feature = "managed"))]
    {
        let _ = world;
        false
    }
}

#[cfg(any(test, feature = "managed"))]
fn discover_managed_tests(
    loaded: bool,
    discover: impl FnOnce() -> Result<Vec<TestDescriptor>, String>,
) -> Result<Vec<TestDescriptor>, String> {
    if !loaded {
        return Ok(Vec::new());
    }
    discover()
}

/// The tests the loaded managed test host declares. Only a build with the
/// managed runtime has one; without it there is nothing to discover.
#[cfg(feature = "managed")]
pub(crate) fn managed_tests(world: &mut World) -> Result<Vec<TestDescriptor>, String> {
    discover_managed_tests(managed_host_loaded(world), || {
        let response =
            acacia_runtime::dispatch_managed_test(world, "{\"op\":\"discover\"}").map_err(|error| error.to_string())?;
        crate::parse_managed_discovery(&response).map_err(|error| error.to_string())
    })
}

/// Starts collecting what C# logs. It is called before the project boots, so the
/// lines its scripts log while they load are kept, and the result goes into the
/// app's world.
#[cfg(feature = "managed")]
pub(crate) fn collect_managed_logs() -> acacia_app::console_plugin::LogReceiverResource {
    acacia_app::console_plugin::LogReceiverResource(acacia_script_cs::ffi::debug::init_log_collector())
}

pub(crate) fn aliases(world: &World) -> BTreeMap<String, NodeId> {
    let mut nodes = Vec::new();
    world.for_each_component::<Name>(IncludeInactive, |entity, name| {
        if let Some(id) = world.get_entity_id(entity) {
            nodes.push((id, name.0.clone()));
        }
    });
    acacia_test::fixture_aliases(nodes)
        .into_iter()
        .map(|(alias, id)| (alias, NodeId::new(id)))
        .collect()
}

#[derive(Clone, Copy)]
struct CompiledFeatures {
    rendering: bool,
    native: bool,
    input: bool,
    ui: bool,
}

pub(crate) fn preflight(info: &AppBootInfo, options: &TestOptions, managed: bool) -> Result<(), TestFailure> {
    preflight_with_features(
        info,
        options,
        managed,
        CompiledFeatures {
            rendering: cfg!(feature = "rendering"),
            native: cfg!(feature = "native"),
            input: cfg!(feature = "input"),
            ui: cfg!(feature = "ui"),
        },
    )
}

fn preflight_with_features(
    info: &AppBootInfo,
    options: &TestOptions,
    managed: bool,
    features: CompiledFeatures,
) -> Result<(), TestFailure> {
    let unavailable = |message: String| TestFailure::new(FailureKind::Capability, message);
    if !options.fixture.is_empty() && info.startup_world.as_deref() != Some(&options.fixture) {
        return Err(unavailable(
            "Player fixture must match the packaged startup world".into(),
        ));
    }
    let has = |name: &str| info.engine_packages.iter().any(|package| package == name);
    let rendering = features.rendering && has("acacia-rendering");
    if (options.presentation == TestPresentation::Offscreen || acacia_test::engine::test_gpu_adapter(options).is_some())
        && !rendering
    {
        return Err(unavailable(
            "GPU-backed Player tests require the rendering package".into(),
        ));
    }
    for requirement in &options.requires {
        let supported = match requirement.as_str() {
            "player" | "app" | "clock.frame" | "clock.fixed" | "logs" | "snapshots" => true,
            "rust" => features.native,
            "csharp" => managed,
            "headless" => options.presentation == TestPresentation::Headless,
            "offscreen" | "render.capture" | "snapshots.image" => {
                rendering && options.presentation == TestPresentation::Offscreen
            }
            "input" => features.input && has("acacia-input"),
            "ui" => features.ui && has("acacia-ui"),
            "physics2d" => has("acacia-physics2d"),
            "physics3d" => has("acacia-physics3d"),
            _ => false,
        };
        if !supported {
            return Err(unavailable(format!(
                "required Player test capability is unavailable: {requirement}"
            )));
        }
    }
    Ok(())
}

pub(crate) fn boot_failure(error: acacia_runtime::AppPreparationError, rejected: Option<TestFailure>) -> TestFailure {
    match error {
        acacia_runtime::AppPreparationError::StartupAndShutdown { .. } => {
            TestFailure::new(FailureKind::Teardown, error.to_string())
        }
        _ => rejected.unwrap_or_else(|| TestFailure::new(FailureKind::Setup, error.to_string())),
    }
}

#[cfg(test)]
#[path = "../tests/runtime_host/fixtures.rs"]
mod tests;
