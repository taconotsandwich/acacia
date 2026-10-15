use super::*;
use acacia_editor_host::project_window::workflow::ProjectUpdate;

pub(super) fn templates() -> Vec<(String, String)> {
    acacia_project::scaffold::bundled_template_presets()
        .map(|presets| {
            presets
                .into_iter()
                .map(|preset| (preset.id, preset.label))
                .collect()
        })
        .unwrap_or_else(|error| {
            tracing::error!(%error, "could not load project templates");
            Vec::new()
        })
}

pub(super) fn open(world: &World) -> PendingDialog {
    PendingDialog::file(
        DialogKind::Project,
        world,
        rfd::AsyncFileDialog::new(),
        FileAction::Folder,
    )
}

pub(super) fn browse(world: &World) -> PendingDialog {
    // Slint starts the picker in the typed location only when it is a
    // folder (`project_actions/projects.rs` 72-92).
    let current = PathBuf::from(&world.resource::<EditorPlatform>().new_project.location);
    let mut dialog = rfd::AsyncFileDialog::new();
    if current.is_dir() {
        dialog = dialog.set_directory(current);
    }
    PendingDialog::file(
        DialogKind::ProjectLocation,
        world,
        dialog,
        FileAction::Folder,
    )
}

pub(super) fn create(
    world: &mut World,
    session: &SessionHandle,
    draft: acacia_editor_host::new_project::NewProjectDraft,
) -> Option<PendingDialog> {
    let update = session.with_services(move |services| {
        services.project_windows().create_from_form(
            &mut services.session().borrow_mut(),
            &draft.name,
            &draft.location,
            &draft.template,
        )
    });
    let Some(update) = update else {
        world.resource_mut::<EditorPlatform>().new_project.error =
            "The editor services are unavailable.".into();
        return None;
    };
    let platform = world.resource_mut::<EditorPlatform>();
    if update.close_form {
        platform.new_project.cancel();
        platform.project_window = None;
    } else if let Some(error) = &update.inline_error {
        platform.new_project.error = error.clone();
    }
    present(world, update)
}

pub(super) fn picked(
    world: &World,
    session: &SessionHandle,
    path: PathBuf,
) -> Option<PendingDialog> {
    session
        .with_services(move |services| {
            services
                .project_windows()
                .open_from_picker(&mut services.session().borrow_mut(), &path)
        })
        .and_then(|update| present(world, update))
}

pub(super) fn recent(
    world: &World,
    session: &SessionHandle,
    path: PathBuf,
) -> Option<PendingDialog> {
    session
        .with_services(move |services| {
            let current = services.project_root();
            services.project_windows().open_recent(
                &mut services.session().borrow_mut(),
                &path,
                current.as_deref(),
            )
        })
        .and_then(|update| present(world, update))
}

fn present(world: &World, update: ProjectUpdate) -> Option<PendingDialog> {
    update.notice.map(|notice| {
        PendingDialog::message(
            DialogKind::ProjectNotice,
            world,
            rfd::AsyncMessageDialog::new()
                .set_title(notice.title)
                .set_description(notice.message)
                .set_level(rfd::MessageLevel::Info)
                .set_buttons(rfd::MessageButtons::Ok),
            |_| DialogResponse::Acknowledged,
        )
    })
}
