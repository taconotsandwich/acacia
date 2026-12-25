use acacia_app::App;
use acacia_ecs::IncludeInactive;

struct PendingScriptAttachPass;

/// Why a pending-script routing pass failed.
///
/// `Unroutable` names authored scripts the engine could not place: a script
/// deleted or renamed since the node was authored, or one no selected script
/// host owns. Those are individually recoverable -- the managed host already
/// warns and skips them -- so the engine warns once, leaves the authored fields
/// on the entity, and keeps going. `Fatal` names a broken engine contract:
/// FFI, managed-call, or response-protocol failure, an absent scripting
/// runtime, or a required-script graph that cannot be ordered. Those still stop
/// a player at boot.
pub(crate) enum PendingScriptRoutingError {
    Unroutable(String),
    Fatal(String),
}

#[derive(Default)]
struct PendingScriptDiagnosticState {
    last_reported: Option<String>,
}

impl acacia_ecs::Resource for PendingScriptDiagnosticState {}

pub fn install_pending_script_attach_pass(app: &mut App) {
    #[cfg(any(feature = "scripting", all(not(target_arch = "wasm32"), feature = "scripting-rs")))]
    acacia_node::plugin::SceneAssetReferences::register(&mut app.world, crate::scene_assets::collect);
    if app.schedule.insert_marker::<PendingScriptAttachPass>() {
        app.schedule.add_frame_end_system(run_pending_script_attach_pass);
    }
}

fn run_pending_script_attach_pass(world: &mut acacia_ecs::World) {
    let diagnostic = frame_routing_diagnostic(super::route_pending_scripts(world));
    report_changed_diagnostic(world, diagnostic);
}

fn frame_routing_diagnostic(outcome: Result<(), PendingScriptRoutingError>) -> Option<String> {
    match outcome {
        Ok(()) => None,
        Err(PendingScriptRoutingError::Unroutable(detail)) => Some(detail),
        Err(PendingScriptRoutingError::Fatal(detail)) => {
            panic!("fatal pending-script routing failure: {detail}");
        }
    }
}

/// Apply the boot policy for a routing outcome: an unroutable authored script
/// is reported through the same warn-once diagnostic the per-frame pass uses --
/// so boot and frame report identically and dedupe against each other -- and
/// the boot continues. Anything fatal is handed back for the caller to fail on.
pub(crate) fn absorb_unroutable_scripts(
    world: &mut acacia_ecs::World,
    outcome: Result<(), PendingScriptRoutingError>,
) -> Result<(), String> {
    match outcome {
        Ok(()) => Ok(()),
        Err(PendingScriptRoutingError::Unroutable(detail)) => {
            report_changed_diagnostic(world, Some(detail));
            Ok(())
        }
        Err(PendingScriptRoutingError::Fatal(detail)) => Err(detail),
    }
}

/// Warn about scripts that wait, once for as long as the same ones do. Without
/// a `diagnostic` nothing waits, and the next one is reported again.
pub(crate) fn report_changed_diagnostic(world: &mut acacia_ecs::World, diagnostic: Option<String>) {
    let Some(diagnostic) = diagnostic else {
        world.remove_resource::<PendingScriptDiagnosticState>();
        return;
    };

    let already_reported = world
        .get_resource::<PendingScriptDiagnosticState>()
        .is_some_and(|state| state.last_reported.as_deref() == Some(diagnostic.as_str()));
    if already_reported {
        return;
    }

    world.insert_resource(PendingScriptDiagnosticState {
        last_reported: Some(diagnostic.clone()),
    });
    tracing::warn!(
        diagnostic_code = "ACACIA_RUNTIME_UNROUTED_SCRIPT",
        diagnostic = %diagnostic,
        "pending authored scripts could not be routed"
    );
}

#[cfg(all(test, feature = "scripting"))]
#[path = "tests/pending_script_diagnostics/managed_policy_tests/mod.rs"]
mod managed_policy_tests;

pub(super) fn reject_unrouted_script_fields(world: &acacia_ecs::World) -> Result<(), String> {
    let owners = world.get_resource::<acacia_script_fields::ScriptReferenceFieldRegistry>();
    let mut failures = Vec::new();
    world.for_each_component::<acacia_script_fields::PendingScriptFields>(IncludeInactive, |entity, pending| {
        let node = world
            .get_entity_id(entity)
            .map_or_else(|| format!("{entity:?}"), |id| id.to_string());
        for script_name in pending.scripts.keys() {
            let reason = if owners
                .as_ref()
                .is_some_and(|owners| owners.contains_script(script_name))
            {
                "its selected script host did not consume it"
            } else {
                "no selected script host owns it"
            };
            failures.push(format!("{script_name} on node {node}: {reason}"));
        }
    });
    failures.sort();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "authored script fields remain after every selected script router: {}",
            failures.join("; ")
        ))
    }
}

#[cfg(all(test, not(feature = "scripting"), feature = "scripting-rs"))]
#[path = "tests/pending_script_diagnostics/mod.rs"]
mod tests;
