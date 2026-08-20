use crate::scenario::reviewed_unroutable_script::exercise_unroutable_script;

use super::super::super::*;

#[test]
fn public_runtime_app_reports_unroutable_script_once_and_runs_later_sentinel() {
    let (mut scope, _) = installed_constructed_scope_with_metadata(metadata());
    scope.install_constructed_workspace().unwrap();
    let scenario_root = scope
        .workspace_paths()
        .expect("constructed workspace must be installed")
        .1
        .to_owned();
    let observation = exercise_unroutable_script(scope.runtime_play_mut().unwrap()).unwrap();

    assert_eq!(observation.diagnostic_count(), 1);
    assert!(observation.diagnostic_name_matches());
    assert_eq!(observation.sentinel_value(), 3);
    assert_eq!(observation.authored_script_count(), 1);

    let report = scope.teardown().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(!scenario_root.exists());
}
