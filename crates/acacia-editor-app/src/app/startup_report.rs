use acacia_editor_protocol::startup::{StartupReport, StartupStatus};

pub(super) fn report_startup(report: &mut StartupReport, status: StartupStatus) {
    if let Some(line) = report.record(status) {
        // The launcher redirects stderr to the project log.
        eprintln!("{line}");
    }
}
