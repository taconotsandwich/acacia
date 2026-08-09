// Proves the recorded name lists reproduce the pins they are replacing.
//
// Every declared suite carries an expected executed count and a digest over the
// sorted passed names. A recorded inventory that reproduces both is the same
// measurement in a readable form, so this is the migration's evidence that
// nothing was weakened on the way. It goes away with the pins it checks.
//
// It deliberately does not require every pin to have been recorded yet. The
// property worth asserting is that each recording matches what it replaces, and
// that holds from the first batch onward; completeness is enforced by the gate
// itself once the pins are gone, because a suite with no recorded inventory
// fails outright from then on.
//
// Only the current host's pins are checked. A suite the file records once, with
// no host suffix, asserts that both hosts run the same tests, so comparing it
// against this host's pin is exactly the right comparison; a suite the file
// splits per host is compared against its own host's section. Running on both
// hosts covers both sets of pins.

/// One declared `(step, package, target)` pin for the current host, flattened
/// out of the step catalog so the comparison reads as a plain table.
struct DeclaredPin {
    key: inventories::InventoryKey,
    expected_executed: usize,
    digest: &'static str,
}

/// Rows whose pins are already known stale on main, measured 2026-08-09. A
/// fresh recording disagrees with them by construction, so they are the
/// expected mismatches and any other one is a recorder fault.
///
/// `breadth.e10.acacia-render` is the entry worth keeping in mind: it runs
/// exactly the pinned number of tests under different names, so only its digest
/// moved. A count-only pin would have called it green forever.
const STALE_ON_MAIN: &[(&str, &str)] = &[
    ("breadth.e9.acacia-collections", "lib"),
    ("breadth.e9.acacia-collections", "test:collections_phase_gate"),
    ("breadth.e10.acacia-audio", "lib"),
    ("breadth.e10.acacia-cloth", "lib"),
    ("breadth.e10.acacia-import", "lib"),
    ("breadth.e10.acacia-light2d", "lib"),
    ("breadth.e10.acacia-material", "lib"),
    ("breadth.e10.acacia-mesh", "lib"),
    ("breadth.e10.acacia-render", "lib"),
    ("breadth.e10.acacia-rhi-metal", "lib"),
    ("breadth.e10.acacia-shader-aot", "lib"),
    ("breadth.e10.acacia-terrain.ffi", "test:ffi"),
    ("breadth.e10.acacia-tilemap", "lib"),
    ("breadth.e11.acacia-console", "lib"),
    ("breadth.e11.acacia-input", "lib"),
    ("breadth.e11.acacia-script-rs", "lib"),
    ("breadth.e11.acacia-script-rs", "test:plugin"),
    ("breadth.e11.acacia-scripting-core", "lib"),
    ("breadth.e11.acacia-scripting-ffi", "lib"),
    ("breadth.e12.acacia-build", "lib"),
    ("breadth.e12.acacia-cli", "lib"),
    ("breadth.e12.acacia-dev-bundle", "lib"),
    ("physics.2d-rapier", "lib"),
    ("physics.3d-rapier", "lib"),
    ("physics.3d-rapier", "test:physics_phase_gate"),
    ("quality.dependency-contract", "test:dependency_contract"),
];

fn declared_pins() -> Vec<DeclaredPin> {
    let Some(host) = current_host_triple() else {
        return Vec::new();
    };
    let mut pins = Vec::new();
    for step in VerifyTier::AllAvailable.steps() {
        let Some(target) = step.evidence_policy.libtest_target() else {
            continue;
        };
        for suite in &target.required_suites {
            let Some(outcome) = suite.current_outcome() else {
                continue;
            };
            let Some(digest) = outcome.passed_inventory_digest else {
                continue;
            };
            if digest == PENDING_PASSED_INVENTORY_DIGEST {
                continue;
            }
            pins.push(DeclaredPin {
                key: inventories::InventoryKey {
                    step_id: step.id.as_str().to_owned(),
                    package: suite.package.to_owned(),
                    target_key: suite.target.descriptor(),
                    host: Some(host.to_owned()),
                },
                expected_executed: outcome.expected_executed,
                digest,
            });
        }
    }
    pins
}

/// A suite the file records once for every host has no host suffix, so fall
/// back to the host-independent section when no host-keyed one exists.
fn recorded_names<'a>(
    recorded: &'a inventories::Shard,
    key: &inventories::InventoryKey,
) -> Option<&'a Vec<String>> {
    recorded.get(key).or_else(|| {
        recorded.get(&inventories::InventoryKey {
            host: None,
            ..key.clone()
        })
    })
}

#[test]
fn recorded_inventories_reproduce_the_digests_they_replace() {
    let recorded = inventories::recorded().expect("checked-in inventories parse");
    let mut mismatched = Vec::new();
    let mut missing = 0usize;
    let mut checked = 0usize;
    for pin in declared_pins() {
        // An empty section under a pin that expects tests is a host split the
        // file declares but that host has not run yet, not a disagreement:
        // there is no measurement in it to replay.
        let names = recorded_names(&recorded, &pin.key)
            .filter(|names| !names.is_empty() || pin.expected_executed == 0);
        let Some(names) = names else {
            missing += 1;
            continue;
        };
        checked += 1;
        let stale = STALE_ON_MAIN.iter().any(|(step_id, target_key)| {
            pin.key.step_id == *step_id && pin.key.target_key == *target_key
        });
        let executed = names.len();
        let digest = libtest_passed_digest(names);
        if digest == pin.digest && executed == pin.expected_executed {
            assert!(
                !stale,
                "{} is listed stale but reproduces its pin; drop it from STALE_ON_MAIN",
                inventories::describe(&pin.key)
            );
            continue;
        }
        if stale {
            continue;
        }
        mismatched.push(format!(
            "{}: recorded {executed} tests digesting {digest}, pinned {} tests digesting {}",
            inventories::describe(&pin.key),
            pin.expected_executed,
            pin.digest
        ));
    }
    assert!(
        mismatched.is_empty(),
        "{} of {checked} recorded inventories disagree with their pins ({missing} pins not yet recorded):\n{}",
        mismatched.len(),
        mismatched.join("\n")
    );
    assert!(
        checked > 0,
        "no declared pin has been recorded yet, so this proves nothing"
    );
}
