use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::{Name, World};
use acacia_runtime::PlayerBootInfo;
use acacia_script_rs::NodeRef;
use acacia_test::{FailureKind, TestDescriptor, TestFailure, TestOptions, TestPresentation};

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

pub(crate) fn managed_tests(world: &mut World) -> Result<Vec<TestDescriptor>, String> {
    #[cfg(feature = "managed")]
    {
        if !managed_host_loaded(world) {
            return Ok(Vec::new());
        }
        let response = acacia_runtime::dispatch_managed_test(world, "{\"op\":\"discover\"}")?;
        crate::parse_managed_discovery(&response)
    }
    #[cfg(not(feature = "managed"))]
    {
        let _ = world;
        Ok(Vec::new())
    }
}

pub(crate) fn aliases(world: &World) -> BTreeMap<String, NodeRef> {
    let mut names = BTreeMap::new();
    let mut ids = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    world.for_each_component::<Name>(|entity, name| {
        if let Some(id) = world.get_entity_id(entity) {
            let node = NodeRef::from_uuid(id);
            ids.insert(id.to_string(), node);
            if names.insert(name.0.clone(), node).is_some() {
                ambiguous.insert(name.0.clone());
            }
        }
    });
    for name in ambiguous {
        names.remove(&name);
    }
    // A user-authored name cannot replace another node's stable UUID alias.
    names.extend(ids);
    names
}

pub(crate) fn preflight(
    info: &PlayerBootInfo,
    options: &TestOptions,
    managed: bool,
) -> Result<(), TestFailure> {
    let unavailable = |message: String| TestFailure::new(FailureKind::Capability, message);
    if !options.fixture.is_empty() && info.startup_world.as_deref() != Some(&options.fixture) {
        return Err(unavailable(
            "Player fixture must match the packaged startup world".into(),
        ));
    }
    let has = |name: &str| info.engine_packages.iter().any(|package| package == name);
    let rendering = cfg!(feature = "rendering") && has("acacia-rendering");
    if options.presentation == TestPresentation::Offscreen && !rendering {
        return Err(unavailable(
            "offscreen Player requires the rendering package".into(),
        ));
    }
    for requirement in &options.requires {
        let supported = match requirement.as_str() {
            "player" | "app" | "clock.frame" | "clock.fixed" | "logs" | "snapshots" => true,
            "rust" => cfg!(feature = "native"),
            "csharp" => managed,
            "headless" => options.presentation == TestPresentation::Headless,
            "offscreen" | "render.capture" | "snapshots.image" => {
                rendering && options.presentation == TestPresentation::Offscreen
            }
            "input" => cfg!(feature = "input") && has("acacia-input"),
            "ui" => cfg!(feature = "ui") && has("acacia-ui"),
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

pub(crate) fn boot_failure(
    error: acacia_runtime::AppPreparationError,
    rejected: Option<TestFailure>,
) -> TestFailure {
    match error {
        acacia_runtime::AppPreparationError::StartupAndShutdown { .. } => {
            TestFailure::new(FailureKind::Teardown, error.to_string())
        }
        _ => rejected.unwrap_or_else(|| TestFailure::new(FailureKind::Setup, error.to_string())),
    }
}
