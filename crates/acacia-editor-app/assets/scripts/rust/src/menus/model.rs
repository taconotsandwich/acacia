use acacia_editor::state::EditorPanelSnapshot;
use acacia_window::{WindowMenu, WindowMenuEntry as Entry, WindowMenuItem, WindowShortcut};

use crate::{authoring::EditorAuthoring, dock::DockFrame, workflow::EditorWorkflow};

pub const GROUPS: [(&str, &str); 12] = [
    ("File", "menu-file"),
    ("New World", "menu-world"),
    ("Open Recent", "menu-recent"),
    ("Edit", "menu-edit"),
    ("Play", "menu-play"),
    ("Node", "menu-node"),
    ("Create", "menu-node-create"),
    ("Assets", "menu-assets"),
    ("Create", "menu-asset-create"),
    ("New Data Asset", "menu-data-assets"),
    ("Window", "menu-window"),
    ("Managed", "menu-managed"),
];

pub fn build(
    snapshot: &EditorPanelSnapshot,
    workflow: &EditorWorkflow,
    dock: Option<&DockFrame>,
    authoring: &EditorAuthoring,
) -> Vec<WindowMenu> {
    let capabilities = acacia_editor::project_capabilities::editor_package_capabilities_for_project(
        std::path::Path::new(&snapshot.project_path),
    );
    let editing = !snapshot.play_session_state.is_active();
    let project = !snapshot.project_path.is_empty();
    let (_, world_2d, world_3d) =
        acacia_editor::project_capabilities::render_authoring_capabilities_for_project(
            std::path::Path::new(&snapshot.project_path),
        )
        .unwrap_or_default();
    let mut worlds = Vec::new();
    if world_3d {
        worlds.push(item(
            "new-world-3d",
            "3D World",
            project && editing,
            Some(("N", false)),
            true,
        ));
    }
    if world_2d {
        worlds.push(item(
            "new-world-2d",
            "2D World",
            project && editing,
            None,
            true,
        ));
    }
    worlds.push(item(
        "new-world",
        "General World",
        project && editing,
        None,
        true,
    ));
    let file = WindowMenu::new(
        "menu-file",
        "File",
        vec![
            Entry::Menu(WindowMenu::new("menu-world", "New World", worlds)),
            item(
                "open-world",
                "Open World…",
                project && editing,
                Some(("O", false)),
                true,
            ),
            Entry::Separator,
            item(
                "save",
                "Save World",
                snapshot.can_save_world && editing,
                Some(("S", false)),
                true,
            ),
            item(
                "save-as",
                "Save World As…",
                snapshot.can_save_world && editing,
                Some(("S", true)),
                true,
            ),
            item(
                "close-world",
                "Close World",
                snapshot.can_save_world && editing,
                None,
                true,
            ),
            Entry::Separator,
            item(
                "build-scripts",
                "Build Scripts",
                project && editing && !workflow.is_building,
                Some(("B", false)),
                true,
            ),
            item(
                "open-build",
                if capabilities.can_open_build_window {
                    "Build…"
                } else {
                    "Build… (enable a platform-build package in Project Settings)"
                },
                capabilities.can_open_build_window && editing && !workflow.is_building,
                None,
                true,
            ),
            Entry::Separator,
            item("new-project", "New Project…", true, None, true),
            item("open-project", "Open Project…", true, None, true),
            recent(snapshot),
            Entry::Separator,
            item("quit", "Exit", true, None, true),
        ],
    );
    let edits = acacia_editor::presentation::commands::EditCommandState {
        playing: !editing,
        can_undo: snapshot.can_undo,
        can_redo: snapshot.can_redo,
        undo_name: snapshot.undo_label.clone(),
        redo_name: snapshot.redo_label.clone(),
        has_selection: !snapshot.selected_node_ids.is_empty(),
        can_rename: true,
        selection_count: snapshot.selected_node_ids.len(),
        ..Default::default()
    }
    .commands();
    let edit = WindowMenu::new(
        "menu-edit",
        "Edit",
        vec![
            item(
                "undo",
                &edits.undo_label,
                edits.undo,
                Some(("Z", false)),
                false,
            ),
            item(
                "redo",
                &edits.redo_label,
                edits.redo,
                Some(("Z", true)),
                false,
            ),
            Entry::Separator,
            item(
                "duplicate",
                "Duplicate",
                edits.duplicate,
                Some(("D", false)),
                false,
            ),
            item("delete", "Delete", edits.delete, None, false),
            item("rename", "Rename", edits.rename, None, false),
            Entry::Separator,
            item(
                "project-settings",
                "Project Settings…",
                project,
                Some(("Comma", false)),
                true,
            ),
        ],
    );
    let mut pause = command(
        "pause",
        "Pause",
        snapshot.play_session_state.is_active(),
        Some(("P", true)),
        true,
    );
    pause.checked = Some(snapshot.play_session_state.is_paused());
    let play = WindowMenu::new(
        "menu-play",
        "Play",
        vec![
            item(
                if snapshot.play_session_state.can_stop() {
                    "stop"
                } else {
                    "play"
                },
                if snapshot.play_session_state.can_stop() {
                    "Stop"
                } else {
                    "Play"
                },
                snapshot.play_session_state.can_stop()
                    || (snapshot.play_session_state.can_enter() && !workflow.is_building),
                Some(("P", false)),
                true,
            ),
            Entry::Item(pause),
            item(
                "step",
                "Step",
                snapshot.play_session_state.is_paused(),
                None,
                true,
            ),
        ],
    );
    let mut panels: Vec<_> = dock
        .into_iter()
        .flat_map(|dock| &dock.menu)
        .map(|panel| {
            let mut item =
                WindowMenuItem::new(format!("panel:{}", panel.id), &panel.title, panel.closable);
            item.checked = Some(panel.open);
            Entry::Item(item)
        })
        .collect();
    panels.push(Entry::Separator);
    panels.push(item("reset-layout", "Reset Layout", true, None, true));
    let mut menus = vec![
        file,
        edit,
        play,
        super::nodes::menu(snapshot, capabilities, authoring),
        super::assets::menu(snapshot, capabilities),
        WindowMenu::new("menu-window", "Window", panels),
    ];
    if !authoring.declarations.menus.is_empty() {
        menus.push(WindowMenu::new(
            "menu-managed",
            "Managed",
            authoring
                .declarations
                .menus
                .iter()
                .map(|entry| {
                    item(
                        &format!("managed:{}", entry.command_id),
                        &entry.unavailable.as_ref().map_or_else(
                            || entry.title.clone(),
                            |reason| format!("{} ({reason})", entry.title),
                        ),
                        editing && entry.unavailable.is_none(),
                        None,
                        true,
                    )
                })
                .collect(),
        ));
    }
    menus
}

pub(crate) fn item(
    id: &str,
    label: &str,
    enabled: bool,
    shortcut: Option<(&str, bool)>,
    allow_in_text: bool,
) -> Entry {
    Entry::Item(command(id, label, enabled, shortcut, allow_in_text))
}

fn command(
    id: &str,
    label: &str,
    enabled: bool,
    shortcut: Option<(&str, bool)>,
    allow_in_text: bool,
) -> WindowMenuItem {
    let mut item = WindowMenuItem::new(id, label, enabled);
    item.shortcut =
        shortcut.map(|(key, shift)| WindowShortcut::new(format!("Keyboard/{key}"), true, shift));
    item.allow_in_text = allow_in_text;
    item
}

pub fn application_menu() -> WindowMenu {
    use acacia_window::WindowSystemMenuItem as System;
    WindowMenu::new(
        "menu-application",
        "Acacia",
        vec![
            Entry::System(System::About),
            Entry::Separator,
            Entry::System(System::Services),
            Entry::Separator,
            Entry::System(System::Hide),
            Entry::System(System::HideOthers),
            Entry::System(System::ShowAll),
            Entry::Separator,
            item("quit", "Quit Acacia", true, Some(("Q", false)), true),
        ],
    )
}

fn recent(snapshot: &EditorPanelSnapshot) -> Entry {
    let mut entries: Vec<_> = snapshot
        .recent_projects
        .iter()
        .map(|project| {
            item(
                &format!("recent:{}", project.path),
                &project.name,
                true,
                None,
                true,
            )
        })
        .collect();
    entries.push(Entry::Separator);
    entries.push(item(
        "clear-recent",
        "Clear Recent Projects",
        !snapshot.recent_projects.is_empty(),
        None,
        true,
    ));
    Entry::Menu(WindowMenu::new("menu-recent", "Open Recent", entries))
}
