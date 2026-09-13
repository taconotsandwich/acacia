use super::*;
use crate::editor::open_in_process;
use crate::editor::tests::sample_project_copy;

#[test]
fn inspect_runs_one_headless_frame_for_core_sample() {
    let (_temp, project) = sample_project_copy("sample-core");
    let (host, mut session) = open_in_process(Some(&project)).unwrap();

    assert_eq!(inspect_project(&host, &mut session, &project).unwrap(), 1);
}
