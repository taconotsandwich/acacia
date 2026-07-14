mod attach;
mod entries;
mod ordering;
mod response;

#[cfg(test)]
mod tests;

use attach::attach_pending_managed_scripts_in_scope;
#[cfg(test)]
use entries::canonicalize_pending_script_component;
use entries::{
    canonicalize_pending_script_names, collect_pending_managed_script_entries,
    encode_pending_managed_script_entries,
};
use response::record_pending_script_attach_failures;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ManagedScriptAttachReport {
    pub(crate) attempted: usize,
    pub(crate) attached: usize,
    pub(crate) failed: usize,
    pub(crate) attempted_names: Vec<String>,
    pub(crate) failed_details: Vec<String>,
}

/// Instantiate and attach managed scripts authored in node data, consuming the
/// `PendingScriptFields` the node loader stamped on spawned entities. Called
/// once at boot after `load_startup_node`, and again every frame at
/// `Phase::PostRender` so node assets spawned at runtime (`World.Spawn` from a
/// script) get their authored scripts too. Each load batch completes Awake and
/// Enable waves before Start enters the recurring script graph.
pub(crate) fn attach_pending_managed_scripts(world: &mut acacia_ecs::World) {
    let _ = attach_pending_managed_scripts_report(world);
}

pub(crate) fn attach_pending_managed_scripts_report(
    world: &mut acacia_ecs::World,
) -> ManagedScriptAttachReport {
    let name_collisions = canonicalize_pending_script_names(world);
    let (entries, skipped, ordering_failures) =
        collect_pending_managed_script_entries(world, &name_collisions);
    if entries.is_empty()
        && name_collisions.is_empty()
        && skipped.is_empty()
        && ordering_failures.is_empty()
    {
        return ManagedScriptAttachReport::default();
    }
    let name_collision_count = name_collisions
        .iter()
        .map(|collision| collision.authored_names.len())
        .sum::<usize>();
    let mut attempted_names = entries
        .iter()
        .map(|entry| entry.script_name.clone())
        .collect::<Vec<_>>();
    attempted_names.extend(
        name_collisions
            .iter()
            .flat_map(|collision| collision.authored_names.iter().cloned()),
    );
    attempted_names.extend(ordering_failures.iter().flat_map(|failure| {
        failure
            .entries
            .iter()
            .map(|entry| entry.script_name.clone())
    }));
    let mut failed_details = name_collisions
        .iter()
        .flat_map(|collision| {
            collision.authored_names.iter().map(|authored_name| {
                format!(
                    "{authored_name} on entity {:#x}: canonical script name {:?} also resolves from [{}]",
                    collision.entity_bits,
                    collision.canonical_name,
                    collision.authored_names.join(", ")
                )
            })
        })
        .collect::<Vec<_>>();
    for failure in &ordering_failures {
        let blocked = failure.blocked_names.join(", ");
        failed_details.extend(failure.entries.iter().map(|entry| {
            format!(
                "{} on entity {:#x}: required-script graph contains a cycle or depends on one among [{}]",
                entry.script_name, failure.entity_bits, blocked
            )
        }));
    }
    let ordering_failure_count = ordering_failures
        .iter()
        .map(|failure| failure.entries.len())
        .sum::<usize>();
    let mut report = ManagedScriptAttachReport {
        attempted: entries.len() + name_collision_count + ordering_failure_count,
        attached: 0,
        failed: name_collision_count + ordering_failure_count,
        attempted_names,
        failed_details,
    };

    if entries.is_empty() && skipped.is_empty() {
        return report;
    }

    let Some(play) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .copied()
    else {
        if !entries.is_empty() {
            report.failed += entries.len();
            record_pending_script_attach_failures(
                &mut report,
                &entries,
                "managed scripting runtime is unavailable",
            );
            tracing::error!(
                "cannot attach {} authored scripts because the managed scripting runtime is unavailable",
                entries.len()
            );
        }
        return report;
    };

    let buffer = encode_pending_managed_script_entries(&entries);
    if buffer.len() > i32::MAX as usize {
        tracing::error!(
            "managed script attach buffer is too large: {} bytes",
            buffer.len()
        );
        report.failed += entries.len();
        record_pending_script_attach_failures(
            &mut report,
            &entries,
            "managed script attach buffer is too large",
        );
        return report;
    }

    let mut scope_result = None;
    let scope_status =
        crate::managed_scripts::run_registered_script_dispatch_scope(world, |world| {
            scope_result = Some(attach_pending_managed_scripts_in_scope(
                world,
                play,
                &buffer,
                &entries,
                &skipped,
                &mut report,
            ));
        });
    if let Err(reason) = scope_status {
        tracing::error!(reason, "failed to scope managed script attachment");
        if entries.is_empty() {
            report.failed_details.push(reason.to_owned());
        } else {
            report.failed += entries.len();
            record_pending_script_attach_failures(&mut report, &entries, reason);
        }
        return report;
    }
    let scope_result = scope_result.expect("script dispatch scope omitted attachment operation");
    report.attached = scope_result.attached;
    report.failed += scope_result.failed;
    if report.failed == 0 {
        tracing::info!(
            "attached {}/{} managed scripts from node data",
            report.attached,
            report.attempted
        );
    } else {
        tracing::warn!(
            "attached {}/{} managed scripts from node data ({} failed)",
            report.attached,
            report.attempted,
            report.failed
        );
    }
    report
}

pub(crate) fn script_type_id_from_name(name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
}
