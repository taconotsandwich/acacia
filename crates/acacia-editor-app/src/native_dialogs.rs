use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll, Waker},
};

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_editor_host::{
    activity_actions::TraceExport,
    document_workflow::{DocumentIntent, DocumentRequest, DocumentUpdate, SaveDecision},
    editor_services::EditorServices,
    file_selection::FileSelection,
    session_thread::SessionHandle,
};
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};
use acacia_window::{WindowCloseRequests, WindowCommands, PRIMARY_WINDOW_ID};

mod projects;

enum DialogKind {
    Project,
    ProjectLocation,
    ProjectNotice,
    Trace(TraceExport),
    SaveWorld(FileSelection),
    ImportAsset(FileSelection),
    SaveChanges,
    World,
}

enum DialogResponse {
    Acknowledged,
    File(Option<PathBuf>),
    SaveChanges(SaveDecision),
}

struct PendingDialog {
    kind: DialogKind,
    future: Pin<Box<dyn Future<Output = DialogResponse> + Send>>,
}

#[derive(Default)]
struct NativeDialogs(Mutex<Option<PendingDialog>>);
impl Resource for NativeDialogs {}

pub fn install(app: &mut App) {
    app.add_resource(EditorPlatform {
        templates: projects::templates(),
        ..EditorPlatform::default()
    });
    app.add_resource(NativeDialogs::default());
    let mut close = WindowCloseRequests::default();
    close.defer(PRIMARY_WINDOW_ID);
    app.add_resource(close);
    app.add_exclusive_system(Phase::LateUpdate, update);
}

fn update(world: &mut World) {
    if world
        .resource_mut::<WindowCloseRequests>()
        .take(PRIMARY_WINDOW_ID)
        && !world.resource::<EditorPlatform>().dialog_open
    {
        world
            .resource_mut::<EditorPlatform>()
            .requests
            .push(PlatformRequest::Document(DocumentIntent::Quit));
    }
    let session = world.resource::<SessionHandle>().clone();
    let mut pending = world
        .resource_mut::<NativeDialogs>()
        .0
        .get_mut()
        .unwrap()
        .take();
    if let Some(dialog) = &mut pending {
        if let Poll::Ready(response) = dialog
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            let dialog = pending.take().unwrap();
            match (dialog.kind, response) {
                (DialogKind::Project, DialogResponse::File(Some(path))) => {
                    pending = projects::picked(&session, path);
                }
                (DialogKind::Project, DialogResponse::File(None)) => {}
                (DialogKind::ProjectLocation, DialogResponse::File(Some(path))) => {
                    world
                        .resource_mut::<EditorPlatform>()
                        .new_project
                        .edit("location", &path.display().to_string());
                }
                (DialogKind::ProjectLocation, DialogResponse::File(None)) => {}
                (DialogKind::ProjectNotice, DialogResponse::Acknowledged) => {}
                (DialogKind::Trace(trace), DialogResponse::File(Some(path))) => {
                    session.with_services(move |services| services.export_trace(trace, &path));
                }
                (DialogKind::Trace(_), DialogResponse::File(None)) => {}
                (DialogKind::ImportAsset(selection), DialogResponse::File(Some(path))) => {
                    if let Some(result) =
                        session.command(move |session| selection.finish(session, &path))
                    {
                        use acacia_editor_host::notifications::{
                            EditorNotification, NotificationKind,
                        };
                        world.resource_mut::<EditorPlatform>().notifications.push(
                            EditorNotification {
                                kind: if result.is_success() {
                                    NotificationKind::Info
                                } else {
                                    NotificationKind::Error
                                },
                                message: result.message,
                            },
                        );
                    }
                }
                (DialogKind::ImportAsset(_), DialogResponse::File(None)) => {}
                (DialogKind::SaveWorld(selection), DialogResponse::File(Some(path))) => {
                    if let Some(result) =
                        session.command(move |session| selection.finish(session, &path))
                    {
                        world.resource_mut::<EditorPlatform>().notifications.push(
                            acacia_editor_host::notifications::EditorNotification::world_saved(
                                &result,
                            ),
                        );
                    }
                }
                (DialogKind::SaveWorld(_), DialogResponse::File(None)) => {}
                (DialogKind::SaveChanges, DialogResponse::SaveChanges(decision)) => {
                    let update = transition(&session, move |services| {
                        services
                            .documents()
                            .borrow_mut()
                            .decide(&mut services.session().borrow_mut(), decision)
                    });
                    pending = present_document_update(world, &session, update);
                }
                (DialogKind::World, DialogResponse::File(path)) => {
                    let update = transition(&session, move |services| {
                        services
                            .documents()
                            .borrow_mut()
                            .choose_world(&mut services.session().borrow_mut(), path.as_deref())
                    });
                    pending = present_document_update(world, &session, update);
                }
                _ => unreachable!("native dialog response must match its request"),
            }
        }
    }
    while pending.is_none() {
        let request = {
            let platform = world.resource_mut::<EditorPlatform>();
            if platform.requests.is_empty() {
                break;
            }
            platform.requests.remove(0)
        };
        pending = match request {
            PlatformRequest::OpenProject => Some(projects::open()),
            PlatformRequest::BrowseProjectLocation => Some(projects::browse(world)),
            PlatformRequest::CreateProject(draft) => projects::create(world, &session, draft),
            PlatformRequest::OpenRecentProject(path) => projects::recent(&session, path),
            PlatformRequest::ImportAsset => session
                .with_session(|session| FileSelection::import(session))
                .flatten()
                .map(|selection| {
                    let directory = selection.directory.clone();
                    let filename = selection.filename.clone();
                    PendingDialog {
                        kind: DialogKind::ImportAsset(selection),
                        future: Box::pin(async move {
                            DialogResponse::File(
                                rfd::AsyncFileDialog::new()
                                    .set_title("Import Asset")
                                    .set_directory(directory)
                                    .set_file_name(filename)
                                    .pick_file()
                                    .await
                                    .map(|file| file.path().to_owned()),
                            )
                        }),
                    }
                }),
            PlatformRequest::SaveWorldAs => session
                .with_session(|session| FileSelection::save_world(session))
                .flatten()
                .map(|selection| {
                    let directory = selection.directory.clone();
                    let filename = selection.filename.clone();
                    PendingDialog {
                        kind: DialogKind::SaveWorld(selection),
                        future: Box::pin(async move {
                            DialogResponse::File(
                                rfd::AsyncFileDialog::new()
                                    .set_directory(directory)
                                    .set_file_name(filename)
                                    .add_filter("Acacia world", &["acacia"])
                                    .save_file()
                                    .await
                                    .map(|file| file.path().to_owned()),
                            )
                        }),
                    }
                }),
            PlatformRequest::Document(intent) => {
                let update = transition(&session, move |services| {
                    services
                        .documents()
                        .borrow_mut()
                        .begin(&mut services.session().borrow_mut(), intent)
                });
                present_document_update(world, &session, update)
            }
            PlatformRequest::ExportTrace => session
                .with_services(|services| services.prepare_trace_export())
                .map(|trace| PendingDialog {
                    kind: DialogKind::Trace(trace),
                    future: Box::pin(async {
                        DialogResponse::File(
                            rfd::AsyncFileDialog::new()
                                .set_file_name("profile.json")
                                .save_file()
                                .await
                                .map(|file| file.path().to_owned()),
                        )
                    }),
                }),
        };
    }
    world.resource_mut::<EditorPlatform>().dialog_open = pending.is_some();
    *world.resource_mut::<NativeDialogs>().0.get_mut().unwrap() = pending;
}

fn transition(
    session: &SessionHandle,
    action: impl FnOnce(&EditorServices) -> DocumentUpdate + Send + 'static,
) -> DocumentUpdate {
    session
        .with_services(move |services| {
            let update = action(services);
            let hints = update
                .commands
                .iter()
                .flat_map(|command| command.refresh_hints.iter().cloned())
                .collect::<Vec<_>>();
            if !hints.is_empty() {
                services
                    .render()
                    .refresh_editor(&mut services.session().borrow_mut(), &hints);
            }
            update
        })
        .unwrap_or_default()
}

fn present_document_update(
    world: &mut World,
    session: &SessionHandle,
    update: DocumentUpdate,
) -> Option<PendingDialog> {
    world
        .resource_mut::<EditorPlatform>()
        .notifications
        .extend(update.notifications);
    match update.request {
        DocumentRequest::None => None,
        DocumentRequest::Quit => {
            world
                .resource_mut::<WindowCommands>()
                .request_close_for(PRIMARY_WINDOW_ID);
            None
        }
        DocumentRequest::SaveChanges(intent) => Some(PendingDialog {
            kind: DialogKind::SaveChanges,
            future: Box::pin(async move {
                let response = rfd::AsyncMessageDialog::new()
                    .set_level(rfd::MessageLevel::Warning)
                    .set_title("Unsaved Changes")
                    .set_description(if intent == DocumentIntent::Quit {
                        "Save changes to the current world before quitting?"
                    } else {
                        "Save changes to the current world?"
                    })
                    .set_buttons(rfd::MessageButtons::YesNoCancel)
                    .show()
                    .await;
                DialogResponse::SaveChanges(match response {
                    rfd::MessageDialogResult::Yes => SaveDecision::Save,
                    rfd::MessageDialogResult::No => SaveDecision::Discard,
                    _ => SaveDecision::Cancel,
                })
            }),
        }),
        DocumentRequest::ChooseWorld => {
            let root = PathBuf::from(&session.read().snapshot.project_path);
            Some(PendingDialog {
                kind: DialogKind::World,
                future: Box::pin(async move {
                    DialogResponse::File(
                        rfd::AsyncFileDialog::new()
                            .set_directory(root)
                            .add_filter("Acacia world", &["acacia"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned()),
                    )
                }),
            })
        }
    }
}
