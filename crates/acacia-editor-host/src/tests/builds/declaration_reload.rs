use acacia_editor::session::EditorJobStatus;

use super::*;
use crate::builds::{BuildRoles, BuildService};
use crate::managed_editor::ManagedEditorDeclarations;
use std::path::Path;
use std::{cell::RefCell, rc::Rc};

use crate::editor_services::{EditorServiceInputs, EditorServices};
use crate::managed_editor::fixture::MANAGED_TEST_LOCK;
use crate::test_support::world_view::TestWorldView;
use acacia_editor::dock::controller::DockState;

#[path = "declaration_reload/managed.rs"]
mod managed;

/// Build the project's client scripts and drive the completion to its end.
fn run_build(
    work: &mut BuildService,
    session: &Rc<RefCell<EditorSession>>,
    services: &Rc<EditorServices>,
) -> EditorJobStatus {
    let start = work.start_scripts(&mut session.borrow_mut(), BuildRoles::CLIENT, false, false);
    assert!(start.worker_started, "{:?}", start.result);
    let job_id = start.job_id.unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    while work.is_building() {
        assert!(std::time::Instant::now() < deadline, "build worker did not settle");
        let mut update = work.poll(&mut session.borrow_mut());
        update.complete_script_builds(session, || services.play_presentation().exit());
        work.continue_pending_builds(&mut session.borrow_mut(), &mut update);
        update.complete_extensions(services);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let status = session
        .borrow()
        .jobs()
        .iter()
        .find(|job| job.id == job_id)
        .unwrap()
        .status
        .clone();
    if status == EditorJobStatus::Failed {
        eprintln!(
            "script build failed: {:#?}",
            session.borrow().snapshot().console_entries
        );
    }
    status
}

fn assert_surfaces(services: &EditorServices, generation: Option<(&str, &str)>) {
    let expected_menus = generation
        .map(|(id, title)| (format!("shell.reload.{id}"), format!("Reload/{title} command")))
        .into_iter()
        .collect::<Vec<_>>();
    let expected_nodes = generation
        .map(|(id, _)| format!("shell.reload.{id}.node"))
        .into_iter()
        .collect::<Vec<_>>();
    let declarations = crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(services);
    let menus = declarations
        .menus
        .iter()
        .filter(|entry| entry.command_id.starts_with("shell.reload."))
        .map(|entry| (entry.command_id.clone(), entry.title.clone()))
        .collect::<Vec<_>>();
    assert_eq!(menus, expected_menus);
    let nodes = declarations
        .nodes
        .iter()
        .filter(|entry| entry.id.starts_with("shell.reload."))
        .map(|entry| entry.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(nodes, expected_nodes);
    let editors = services
        .managed_editor()
        .borrow()
        .component_editors
        .iter()
        .filter(|entry| entry.editor_type.starts_with("Reload."))
        .map(|entry| entry.editor_type.clone())
        .collect::<Vec<_>>();
    let expected_editors = generation
        .map(|(_, title)| format!("Reload.{title}Editor"))
        .into_iter()
        .collect::<Vec<_>>();
    assert_eq!(editors, expected_editors);
}

struct BuildFixtureHost {
    work: BuildService,
    services: Rc<EditorServices>,
    session: Rc<RefCell<EditorSession>>,
    declarations: Rc<RefCell<ManagedEditorDeclarations>>,
}

impl BuildFixtureHost {
    fn new(project: &Path) -> Self {
        crate::initialize_editor_registry();
        let (mut session, _) = EditorSession::open_project(project, None).unwrap();
        // Hosts open projects with a component manifest installed, and node
        // creation entries resolve against it. Install the built-in manifest the
        // shell surfaces fell back to.
        session.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        let session = Rc::new(RefCell::new(session));
        let declarations = Rc::default();
        let (_, logs) = acacia_console::LogCollector::channel();
        let services = Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: session.clone(),
                managed_editor: declarations,
                dock: DockState::new(),
                world_views: Some(crate::world_view::WorldViews {
                    viewport: Box::new(TestWorldView::new(1, 1)),
                    asset_preview: Box::new(TestWorldView::new(1, 1)),
                    game_view: Box::new(TestWorldView::new(1, 1)),
                    thumbnails: Box::new(TestWorldView::new(1, 1)),
                }),
                logs,
            })
            .unwrap(),
        );
        services.initialize_extensions(true, &|_| {}).unwrap();
        let declarations = services.managed_editor().clone();
        Self {
            work: BuildService::new(),
            services,
            session,
            declarations,
        }
    }

    fn rebuild(&mut self) -> EditorJobStatus {
        run_build(&mut self.work, &self.session, &self.services)
    }

    fn assert_generation(&self, generation: Option<(&str, &str)>) {
        assert_surfaces(&self.services, generation);
    }
}

impl Drop for BuildFixtureHost {
    fn drop(&mut self) {
        self.work.shutdown();
        self.services.shutdown_with_host();
    }
}
