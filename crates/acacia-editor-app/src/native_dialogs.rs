use std::path::PathBuf;

use acacia_app::{App, FrameDemand};
use acacia_ecs::{Phase, World};
use acacia_editor_host::{
    activity_actions::TraceExport,
    document_workflow::{DocumentIntent, DocumentRequest, DocumentUpdate, SaveDecision},
    editor_services::EditorServices,
    file_selection::FileSelection,
    play_presentation::RebuildDecision,
    session_thread::SessionHandle,
};
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCloseRequests, WindowCommands, native_dialogs::ActiveNativeDialog};

mod projects;
mod rebuild;
mod requests;
#[cfg(test)]
#[path = "tests/native_dialogs/mod.rs"]
mod tests;
mod window_close;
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
    WindowClose(acacia_editor_host::managed_editor::WindowClosePrompt),
    World,
    Rebuild,
}

enum DialogResponse {
    Acknowledged,
    File(Option<PathBuf>),
    SaveChanges(SaveDecision),
    Rebuild(RebuildDecision),
}

type NativeDialogs = ActiveNativeDialog<PendingDialog>;

#[derive(Default)]
struct ReturnToLauncher(bool);

impl acacia_core::Resource for ReturnToLauncher {}

fn set_return_to_launcher(world: &mut World, returning: bool) {
    world.resource_mut::<ReturnToLauncher>().0 = returning;
}

fn take_return_to_launcher(world: &mut World) -> bool {
    std::mem::take(&mut world.resource_mut::<ReturnToLauncher>().0)
}

pub fn install(app: &mut App) {
    app.add_resource(EditorPlatform {
        templates: projects::templates(),
        ..EditorPlatform::default()
    });
    app.add_resource(NativeDialogs::default());
    app.add_resource(ReturnToLauncher::default());
    if app.world.get_resource::<WindowCloseRequests>().is_none() {
        app.add_resource(WindowCloseRequests::default());
    }
    app.world.resource_mut::<WindowCloseRequests>().defer(PRIMARY_WINDOW_ID);
    app.add_exclusive_system(Phase::LateUpdate, update);
}

fn update(world: &mut World) {
    update_with(world, spawn_launcher);
}

fn update_with(world: &mut World, mut start_launcher: impl FnMut()) {
    if world.resource_mut::<WindowCloseRequests>().take(PRIMARY_WINDOW_ID)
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
    let mut pending = world.resource_mut::<NativeDialogs>().take();
    if let Some(dialog) = &mut pending {
        // The answer arrives on another thread; it wakes the host for the
        // frame that takes it in.
        if let Some(response) = dialog.dialog.poll(&demand) {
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
                // Slint posts no toast for an import, a move or a Save As
                // (`browser.rs` 70-92, `edit.rs` 15-37, `world.rs` 114-137).
                (
                    DialogKind::ImportAsset(selection)
                    | DialogKind::MoveAsset(selection)
                    | DialogKind::SaveWorld(selection),
                    DialogResponse::File(Some(path)),
                ) => {
                    session.command(move |session| selection.finish(session, &path));
                }
                (
                    DialogKind::ImportAsset(_) | DialogKind::MoveAsset(_) | DialogKind::SaveWorld(_),
                    DialogResponse::File(None),
                ) => {}
                (DialogKind::SaveChanges, DialogResponse::SaveChanges(decision)) => {
                    pending = answer_save_changes(world, &session, decision, &mut start_launcher);
                }
                (DialogKind::WindowClose(prompt), DialogResponse::SaveChanges(decision)) => {
                    window_close::decide(world, &session, prompt, decision);
                }
                (DialogKind::World, DialogResponse::File(path)) => {
                    let update = transition(&session, move |services| {
                        services
                            .documents()
                            .borrow_mut()
                            .choose_world(&mut services.session().borrow_mut(), path.as_deref())
                    });
                    pending = present_document_update(world, &session, update, &mut start_launcher);
                }
                (DialogKind::Rebuild, DialogResponse::Rebuild(decision)) => {
                    rebuild::decide(world, &session, decision);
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
            PlatformRequest::ReturnToLauncher => {
                set_return_to_launcher(world, true);
                let update = transition(&session, |services| {
                    services
                        .documents()
                        .borrow_mut()
                        .begin(&mut services.session().borrow_mut(), DocumentIntent::Quit)
                });
                present_document_update(world, &session, update, &mut start_launcher)
            }
            PlatformRequest::MoveAsset(selection) => {
                let dialog = rfd::AsyncFileDialog::new()
                    .set_directory(&selection.directory)
                    .set_file_name(&selection.filename);
                Some(PendingDialog::file(
                    DialogKind::MoveAsset(selection),
                    world,
                    dialog,
                    FileAction::Save,
                ))
            }
            PlatformRequest::AssetSource { relative, path, reveal } => {
                let result = if reveal {
                    opener::reveal(&path)
                } else {
                    opener::open(&path)
                };
                let entry = asset_source_entry(&relative, reveal, result);
                session.with_session(move |session| session.push_console_entry(entry));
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
                            .set_file_name(filename),
                        FileAction::Save,
                    )
                }),
            PlatformRequest::RebuildBeforePlay(prompt) => Some(rebuild::prompt(world, prompt)),
            PlatformRequest::WindowClose(prompt) => Some(window_close::prompt(world, prompt)),
            PlatformRequest::OpenUrl(url) => {
                if let Err(error) = opener::open_browser(&url) {
                    let entry = open_url_error(&url, error);
                    session.with_session(move |session| session.push_console_entry(entry));
                }
                None
            }
            PlatformRequest::Document(intent) => {
                set_return_to_launcher(world, false);
                let update = transition(&session, move |services| {
                    services
                        .documents()
                        .borrow_mut()
                        .begin(&mut services.session().borrow_mut(), intent)
                });
                present_document_update(world, &session, update, &mut start_launcher)
            }
            PlatformRequest::ExportTrace => {
                session
                    .with_services(|services| services.prepare_trace_export())
                    .map(|trace| {
                        PendingDialog::file(
                            DialogKind::Trace(trace),
                            world,
                            rfd::AsyncFileDialog::new().set_file_name("profile.json"),
                            FileAction::Save,
                        )
                    })
            }
        };
    }
    world.resource_mut::<EditorPlatform>().dialog_open = pending.is_some();
    world.resource_mut::<NativeDialogs>().set(pending);
    if changed {
        demand.request_frame();
    }
}

/// The console line Slint writes after revealing or opening an asset's
/// source, naming it by its project path (`asset_actions/edit.rs` 51-106).
fn asset_source_entry(
    relative: &str,
    reveal: bool,
    result: Result<(), impl std::fmt::Display>,
) -> acacia_editor::state::ConsoleEntry {
    use acacia_editor::state::ConsoleEntry;
    match (result, reveal) {
        (Ok(()), true) => ConsoleEntry::info(format!("Revealed {relative} in the file manager."), "assets"),
        (Ok(()), false) => ConsoleEntry::info(format!("Opened {relative} in the default app."), "assets"),
        (Err(error), true) => ConsoleEntry::error(format!("Failed to reveal {relative}: {error}"), "assets"),
        (Err(error), false) => ConsoleEntry::error(format!("Failed to open {relative}: {error}"), "assets"),
    }
}

/// The console line written when the browser does not open a page.
fn open_url_error(url: &str, error: impl std::fmt::Display) -> acacia_editor::state::ConsoleEntry {
    acacia_editor::state::ConsoleEntry::error(format!("Failed to open {url}: {error}"), "editor")
}

fn spawn_launcher() {
    let socket = acacia_paths::runtime::runtime_dir().join(acacia_editor_protocol::launcher::LAUNCHER_SOCKET_FILE);
    try_spawn_or_focus_launcher(&socket, || {
        let Ok(exe) = std::env::current_exe() else {
            tracing::warn!("could not resolve editor executable to launch the launcher");
            return;
        };
        let Some(layout) = acacia_paths::install::InstallLayout::of_executable(&exe) else {
            tracing::warn!("no install layout around {} to launch the launcher", exe.display());
            return;
        };
        let launcher = layout.tool(acacia_paths::install::Tool::Launcher);
        let mut command = std::process::Command::new(&launcher);
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Err(error) = command.spawn() {
            tracing::warn!(%error, path = %launcher.display(), "failed to launch launcher");
        }
    });
}

fn try_spawn_or_focus_launcher(socket: &std::path::Path, spawn: impl FnOnce()) -> bool {
    match acacia_editor_protocol::launcher::send_focus(socket) {
        Ok(true) => return false,
        Ok(false) => {}
        Err(error) => {
            tracing::warn!(%error, socket = %socket.display(), "could not reach running launcher");
        }
    }
    spawn();
    true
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

fn save_decision(response: rfd::MessageDialogResult) -> DialogResponse {
    DialogResponse::SaveChanges(match response {
        rfd::MessageDialogResult::Yes => SaveDecision::Save,
        rfd::MessageDialogResult::No => SaveDecision::Discard,
        _ => SaveDecision::Cancel,
    })
}

fn answer_save_changes(
    world: &mut World,
    session: &SessionHandle,
    decision: SaveDecision,
    start_launcher: impl FnOnce(),
) -> Option<PendingDialog> {
    let update = transition(session, move |services| {
        services
            .documents()
            .borrow_mut()
            .decide(&mut services.session().borrow_mut(), decision)
    });
    present_document_update(world, session, update, start_launcher)
}

fn present_document_update(
    world: &mut World,
    session: &SessionHandle,
    update: DocumentUpdate,
    start_launcher: impl FnOnce(),
) -> Option<PendingDialog> {
    world
        .resource_mut::<EditorPlatform>()
        .notifications
        .extend(update.notifications);
    match update.request {
        DocumentRequest::None => {
            set_return_to_launcher(world, false);
            None
        }
        DocumentRequest::Quit => {
            if take_return_to_launcher(world) {
                start_launcher();
            }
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
            save_decision,
        )),
        DocumentRequest::ApplyPreview(unsaved) => Some(PendingDialog::message(
            DialogKind::SaveChanges,
            world,
            rfd::AsyncMessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title(unsaved.prompt.title)
                .set_description(unsaved.prompt.description)
                .set_buttons(rfd::MessageButtons::YesNoCancel),
            save_decision,
        )),
        DocumentRequest::ChooseWorld => {
            let mut dialog = rfd::AsyncFileDialog::new();
            if let Some(root) = session.with_services(|services| services.project_root()).flatten() {
                dialog = dialog.set_directory(root);
            }
            Some(PendingDialog::file(DialogKind::World, world, dialog, FileAction::Open))
        }
    }
}
