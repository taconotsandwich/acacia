use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll},
};

use acacia_app::{App, FrameDemand};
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
mod requests;
use requests::{FileAction, PendingDialog};

enum DialogKind {
    Project,
    ProjectLocation,
    ProjectNotice,
    Trace(TraceExport),
    SaveWorld(FileSelection),
    ImportAsset(FileSelection),
    MoveAsset(FileSelection),
    SaveChanges,
    World,
}

enum DialogResponse {
    Acknowledged,
    File(Option<PathBuf>),
    SaveChanges(SaveDecision),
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
    let demand = world.resource::<FrameDemand>().clone();
    // The editor script reads what a dialog answer or a request changed on the
    // next frame, so either one asks for it.
    let mut changed = false;
    let mut pending = world
        .resource_mut::<NativeDialogs>()
        .0
        .get_mut()
        .unwrap()
        .take();
    if let Some(dialog) = &mut pending {
        // The answer arrives on another thread; it wakes the host for the
        // frame that takes it in.
        if let Poll::Ready(response) = dialog
            .future
            .as_mut()
            .poll(&mut Context::from_waker(&demand.waker()))
        {
            changed = true;
            let dialog = pending.take().unwrap();
            match (dialog.kind, response) {
                (DialogKind::Project, DialogResponse::File(Some(path))) => {
                    pending = projects::picked(world, &session, path);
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
                (
                    DialogKind::ImportAsset(selection) | DialogKind::MoveAsset(selection),
                    DialogResponse::File(Some(path)),
                ) => {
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
                (
                    DialogKind::ImportAsset(_) | DialogKind::MoveAsset(_),
                    DialogResponse::File(None),
                ) => {}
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
        changed = true;
        pending = match request {
            PlatformRequest::OpenProject => Some(projects::open(world)),
            PlatformRequest::BrowseProjectLocation => Some(projects::browse(world)),
            PlatformRequest::CreateProject(draft) => projects::create(world, &session, draft),
            PlatformRequest::OpenRecentProject(path) => projects::recent(world, &session, path),
            PlatformRequest::MoveAsset(selection) => {
                let dialog = rfd::AsyncFileDialog::new()
                    .set_title("Move Asset")
                    .set_directory(&selection.directory)
                    .set_file_name(&selection.filename);
                Some(PendingDialog::file(
                    DialogKind::MoveAsset(selection),
                    world,
                    dialog,
                    FileAction::Save,
                ))
            }
            PlatformRequest::AssetSource { path, reveal } => {
                let result = if reveal {
                    opener::reveal(&path)
                } else {
                    opener::open(&path)
                };
                let message = match result {
                    Ok(()) => acacia_editor::state::ConsoleEntry::info(
                        format!(
                            "{} {}.",
                            if reveal { "Revealed" } else { "Opened" },
                            path.display()
                        ),
                        "assets",
                    ),
                    Err(error) => acacia_editor::state::ConsoleEntry::error(
                        format!(
                            "Failed to {} {}: {error}",
                            if reveal { "reveal" } else { "open" },
                            path.display()
                        ),
                        "assets",
                    ),
                };
                session.with_session(move |session| session.push_console_entry(message));
                None
            }
            PlatformRequest::ImportAsset => session
                .with_session(|session| FileSelection::import(session))
                .flatten()
                .map(|selection| {
                    let directory = selection.directory.clone();
                    let filename = selection.filename.clone();
                    PendingDialog::file(
                        DialogKind::ImportAsset(selection),
                        world,
                        rfd::AsyncFileDialog::new()
                            .set_title("Import Asset")
                            .set_directory(directory)
                            .set_file_name(filename),
                        FileAction::Open,
                    )
                }),
            PlatformRequest::SaveWorldAs => session
                .with_session(|session| FileSelection::save_world(session))
                .flatten()
                .map(|selection| {
                    let directory = selection.directory.clone();
                    let filename = selection.filename.clone();
                    PendingDialog::file(
                        DialogKind::SaveWorld(selection),
                        world,
                        rfd::AsyncFileDialog::new()
                            .set_directory(directory)
                            .set_file_name(filename)
                            .add_filter("Acacia world", &["acacia"]),
                        FileAction::Save,
                    )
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
                .map(|trace| {
                    PendingDialog::file(
                        DialogKind::Trace(trace),
                        world,
                        rfd::AsyncFileDialog::new().set_file_name("profile.json"),
                        FileAction::Save,
                    )
                }),
        };
    }
    world.resource_mut::<EditorPlatform>().dialog_open = pending.is_some();
    *world.resource_mut::<NativeDialogs>().0.get_mut().unwrap() = pending;
    if changed {
        demand.request_frame();
    }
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
        DocumentRequest::SaveChanges(intent) => Some(PendingDialog::message(
            DialogKind::SaveChanges,
            world,
            rfd::AsyncMessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Unsaved Changes")
                .set_description(if intent == DocumentIntent::Quit {
                    "Save changes to the current world before quitting?"
                } else {
                    "Save changes to the current world?"
                })
                .set_buttons(rfd::MessageButtons::YesNoCancel),
            |response| {
                DialogResponse::SaveChanges(match response {
                    rfd::MessageDialogResult::Yes => SaveDecision::Save,
                    rfd::MessageDialogResult::No => SaveDecision::Discard,
                    _ => SaveDecision::Cancel,
                })
            },
        )),
        DocumentRequest::ChooseWorld => {
            let root = PathBuf::from(&session.read().snapshot.project_path);
            Some(PendingDialog::file(
                DialogKind::World,
                world,
                rfd::AsyncFileDialog::new()
                    .set_directory(root)
                    .add_filter("Acacia world", &["acacia"]),
                FileAction::Open,
            ))
        }
    }
}
