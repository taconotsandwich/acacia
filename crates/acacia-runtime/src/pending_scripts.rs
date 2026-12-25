mod attach;
pub(crate) mod entries;
mod ordering;
mod requirements;
mod response;

#[cfg(test)]
#[path = "tests/pending_scripts/mod.rs"]
mod tests;

use attach::attach_pending_managed_scripts_in_scope;
use entries::{collect_pending_managed_script_entries, encode_pending_managed_script_entries};
use requirements::complete_pending_requirements;
use response::record_pending_script_attach_failures;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ManagedScriptAttachReport {
    pub(crate) attempted: usize,
    pub(crate) attached: usize,
    pub(crate) failed: usize,
    pub(crate) attempted_names: Vec<String>,
    pub(crate) failed_details: Vec<String>,
    /// The authored scripts absent from the committed managed type registry,
    /// one entry each. They have not failed: they stay pending until a reload
    /// brings their type. An omitted response record alone is not enough: a
    /// registered script can also disappear after construction or bind
    /// failure, and that is an integrity failure. Only a script the registry
    /// confirms as missing waits, so every new or ambiguous failure path
    /// counts as `failed`.
    pub(crate) waiting: Vec<String>,
}

impl ManagedScriptAttachReport {
    /// What failed to attach, if anything did.
    pub(crate) fn failure(&self) -> Option<String> {
        if self.failed == 0 {
            return None;
        }
        let details = if self.failed_details.is_empty() {
            self.attempted_names.join(", ")
        } else {
            self.failed_details.join("; ")
        };
        Some(format!(
            "failed to attach {}/{} authored managed scripts: {details}",
            self.failed, self.attempted
        ))
    }

    /// Which scripts wait for their type, if any do. The same scripts give the
    /// same text, whatever attached beside them, so a warning is told from the
    /// last one by it.
    pub(crate) fn waiting_diagnostic(&self) -> Option<String> {
        (!self.waiting.is_empty()).then(|| {
            let mut waiting = self.waiting.iter().map(String::as_str).collect::<Vec<_>>();
            waiting.sort_unstable();
            format!(
                "{} authored managed script(s) wait for their type: {}",
                waiting.len(),
                waiting.join("; ")
            )
        })
    }
}

/// Instantiate and attach managed scripts authored in node data, consuming the
/// `PendingScriptFields` the node loader stamped on spawned entities. Called
/// once at boot after `load_startup_node`, and again at the end of every frame
/// (`Phase::PostRender`, or `Schedule::end_unrendered_frame` in a frame that
/// does not render) so node assets spawned at runtime (`World.Spawn` from a
/// script) get their authored scripts too. What each pending script requires
/// and the entity lacks is staged or added first, with its defaults. Each load
/// batch completes Awake and Enable waves before Start enters the recurring
/// script graph.
#[cfg(test)]
pub(crate) fn attach_pending_managed_scripts(world: &mut acacia_ecs::World) {
    let _ = attach_pending_managed_scripts_report(world);
}

pub(crate) fn attach_pending_managed_scripts_report(world: &mut acacia_ecs::World) -> ManagedScriptAttachReport {
    let requirement_failures = complete_pending_requirements(world);
    let (entries, ordering_failures) = collect_pending_managed_script_entries(world, &requirement_failures);
    if entries.is_empty() && ordering_failures.is_empty() && requirement_failures.is_empty() {
        return ManagedScriptAttachReport::default();
    }
    let mut attempted_names = entries
        .iter()
        .map(|entry| entry.script_name.clone())
        .collect::<Vec<_>>();
    attempted_names.extend(
        ordering_failures
            .iter()
            .flat_map(|failure| failure.entries.iter().map(|entry| entry.script_name.clone())),
    );
    attempted_names.extend(requirement_failures.iter().map(|failure| failure.script_name.clone()));
    let mut failed_details = requirement_failures
        .iter()
        .map(|failure| {
            format!(
                "{} on entity {:#x}: {}",
                failure.script_name, failure.entity_bits, failure.detail
            )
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
        attempted: entries.len() + ordering_failure_count + requirement_failures.len(),
        attached: 0,
        failed: ordering_failure_count + requirement_failures.len(),
        attempted_names,
        failed_details,
        waiting: Vec::new(),
    };

    if entries.is_empty() {
        return report;
    }

    let Some(play) = world
        .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
        .map(|play| *play)
    else {
        if !entries.is_empty() {
            report.failed += entries.len();
            record_pending_script_attach_failures(&mut report, &entries, "managed scripting runtime is unavailable");
            tracing::error!(
                "cannot attach {} authored scripts because the managed scripting runtime is unavailable",
                entries.len()
            );
        }
        return report;
    };

    let buffer = encode_pending_managed_script_entries(&entries);
    if buffer.len() > i32::MAX as usize {
        tracing::error!("managed script attach buffer is too large: {} bytes", buffer.len());
        report.failed += entries.len();
        record_pending_script_attach_failures(&mut report, &entries, "managed script attach buffer is too large");
        return report;
    }

    let mut scope_result = None;
    let scope_status = crate::managed_scripts::run_registered_script_dispatch_scope(world, |world| {
        scope_result = Some(attach_pending_managed_scripts_in_scope(
            world,
            play,
            &buffer,
            &entries,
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
    if report.failed > 0 {
        tracing::warn!(
            "attached {}/{} managed scripts from node data ({} failed)",
            report.attached,
            report.attempted,
            report.failed
        );
    } else if report.attached > 0 {
        tracing::info!(
            "attached {}/{} managed scripts from node data",
            report.attached,
            report.attempted
        );
    }
    report
}

pub(crate) fn script_type_id_from_name(name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
}
