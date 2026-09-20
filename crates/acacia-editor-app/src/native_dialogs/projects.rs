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

pub(super) fn open() -> PendingDialog {
    PendingDialog {
        kind: DialogKind::Project,
        future: Box::pin(async {
            DialogResponse::File(
                rfd::AsyncFileDialog::new()
                    .set_title("Open Acacia Project")
                    .pick_folder()
                    .await
                    .map(|file| file.path().to_owned()),
            )
        }),
    }
}

pub(super) fn browse(world: &World) -> PendingDialog {
    let directory = world
        .resource::<EditorPlatform>()
        .new_project
        .location
        .clone();
    PendingDialog {
        kind: DialogKind::ProjectLocation,
        future: Box::pin(async move {
            DialogResponse::File(
                rfd::AsyncFileDialog::new()
                    .set_title("Project Location")
                    .set_directory(directory)
                    .pick_folder()
                    .await
                    .map(|file| file.path().to_owned()),
            )
        }),
    }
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
    present(update)
}

pub(super) fn picked(session: &SessionHandle, path: PathBuf) -> Option<PendingDialog> {
    session
        .with_services(move |services| {
            services
                .project_windows()
                .open_from_picker(&mut services.session().borrow_mut(), &path)
        })
        .and_then(present)
}

pub(super) fn recent(session: &SessionHandle, path: PathBuf) -> Option<PendingDialog> {
    session
        .with_services(move |services| {
            let current = services.project_root();
            services.project_windows().open_recent(
                &mut services.session().borrow_mut(),
                &path,
                current.as_deref(),
            )
        })
        .and_then(present)
}

fn present(update: ProjectUpdate) -> Option<PendingDialog> {
    update.notice.map(|notice| PendingDialog {
        kind: DialogKind::ProjectNotice,
        future: Box::pin(async move {
            rfd::AsyncMessageDialog::new()
                .set_title(notice.title)
                .set_description(notice.message)
                .set_level(rfd::MessageLevel::Info)
                .set_buttons(rfd::MessageButtons::Ok)
                .show()
                .await;
            DialogResponse::Acknowledged
        }),
    })
}
