use acacia_editor::{presentation::play::play_chrome_state, state::EditorPanelSnapshot};
use acacia_editor_host::managed_editor::{ShortcutChord, presentation::ManagedMenuEntry};
use acacia_window::{WindowMenu, WindowMenuEntry as Entry, WindowMenuItem, WindowShortcut};

use crate::{authoring::EditorAuthoring, dock::DockFrame, workflow::EditorWorkflow};

pub const GROUPS: [(&str, &str); 14] = [
    ("File", "menu-file"),
    ("New World", "menu-world"),
    ("Open Recent", "menu-recent"),
    ("Edit", "menu-edit"),
    ("Play", "menu-play"),
    ("Lighting", "menu-lighting"),
    ("Node", "menu-node"),
    ("Create", "menu-node-create"),
    ("Assets", "menu-assets"),
    ("Create", "menu-asset-create"),
    ("New Data Asset", "menu-data-assets"),
    ("Window", "menu-window"),
    ("Overlays", "menu-overlays"),
    ("Managed", "menu-managed"),
];

/// The bar's menus. A `native` bar (macOS) places each declared item by its
/// path; the window's own bar holds fixed groups, so there declared items
/// stay in Managed and the Assets menu.
pub fn build(
    snapshot: &EditorPanelSnapshot,
    workflow: &EditorWorkflow,
    dock: Option<&DockFrame>,
    authoring: &EditorAuthoring,
    native: bool,
) -> Vec<WindowMenu> {
    let capabilities = acacia_editor::project_capabilities::editor_package_capabilities_for_project(
        std::path::Path::new(&snapshot.project_path),
    );
    let editing = !snapshot.play_session_state.is_active();
    let (_, world_2d, world_3d) =
        acacia_editor::project_capabilities::render_authoring_capabilities_for_project(
            std::path::Path::new(&snapshot.project_path),
        )
        .unwrap_or_default();
    // Slint's File items carry no enable rule but these: New World and Open
    // World… work without a project (`main.slint` 74-189).
    let mut worlds = Vec::new();
    if world_3d {
        worlds.push(item(
            "new-world-3d",
            "3D World",
            true,
            Some(("KeyN", false)),
            true,
        ));
    }
    if world_2d {
        worlds.push(item("new-world-2d", "2D World", true, None, true));
    }
    worlds.push(item("new-world", "General World", true, None, true));
    let world = snapshot.can_save_world && editing;
    let build = editing && !workflow.is_building;
    let file = WindowMenu::new(
        "menu-file",
        "File",
        vec![
            Entry::Menu(WindowMenu::new("menu-world", "New World", worlds)),
            item(
                "open-world",
                "Open World…",
                true,
                Some(("KeyO", false)),
                true,
            ),
            Entry::Separator,
            item("save", "Save World", world, Some(("KeyS", false)), true),
            item(
                "save-as",
                "Save World As…",
                world,
                Some(("KeyS", true)),
                true,
            ),
            item("close-world", "Close World", world, None, true),
            Entry::Separator,
            item(
                "build-scripts",
                "Build Scripts",
                build,
                Some(("KeyB", false)),
                true,
            ),
            item(
                "open-build",
                if capabilities.can_open_build_window {
                    "Build…"
                } else {
                    "Build… (enable a platform-build package in Project Settings)"
                },
                capabilities.can_open_build_window && build,
                None,
                true,
            ),
            Entry::Separator,
            item("new-project", "New Project…", true, None, true),
            item(
                "open-project",
                "Open Project…",
                true,
                Some(("KeyO", true)),
                true,
            ),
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
        has_selection: !snapshot.selected_node_id.is_empty(),
        // Slint's inspector can rename its node target; its selection count
        // is zero for any other target (`inspector_state.rs`).
        can_rename: snapshot
            .nodes
            .iter()
            .any(|node| node.id == snapshot.inspector_target_id),
        selection_count: snapshot.inspector_selection_count,
        ..Default::default()
    }
    .commands();
    let mut rename = command("rename", "Rename", edits.rename, None, false);
    rename.shortcut = Some(WindowShortcut::new("Keyboard/F2", false, false));
    let edit = WindowMenu::new(
        "menu-edit",
        "Edit",
        vec![
            item(
                "undo",
                &edits.undo_label,
                edits.undo,
                Some(("KeyZ", false)),
                false,
            ),
            item(
                "redo",
                &edits.redo_label,
                edits.redo,
                Some(("KeyZ", true)),
                false,
            ),
            Entry::Separator,
            item(
                "duplicate",
                "Duplicate",
                edits.duplicate,
                Some(("KeyD", false)),
                false,
            ),
            item("delete", "Delete", edits.delete, None, false),
            Entry::Item(rename),
            Entry::Separator,
            item(
                "project-settings",
                "Project Settings…",
                true,
                Some(("Comma", false)),
                true,
            ),
        ],
    );
    let state = play_chrome_state(snapshot.play_session_state);
    let mut pause = command(
        "pause",
        "Pause",
        state.can_pause,
        Some(("KeyP", true)),
        true,
    );
    pause.checked = Some(state.paused);
    let play = WindowMenu::new(
        "menu-play",
        "Play",
        vec![
            item(
                if state.can_stop { "stop" } else { "play" },
                if state.playing { "Stop" } else { "Play" },
                state.can_stop || (state.can_enter && !workflow.is_building),
                Some(("KeyP", false)),
                true,
            ),
            Entry::Item(pause),
            item("step", "Step", state.can_step, None, true),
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
    if let Some(overlays) = overlays(authoring) {
        panels.push(overlays);
    }
    panels.push(item("reset-layout", "Reset Layout", true, None, true));
    let mut assets = super::assets::menu(snapshot, capabilities);
    if !native {
        // A declared `Assets/...` item ends the Assets menu, titled with the
        // rest of its path.
        if !authoring.declarations.asset_menus.is_empty() {
            assets.entries.push(Entry::Separator);
        }
        for entry in &authoring.declarations.asset_menus {
            let mut entry = entry.clone();
            if let Some(title) = entry.title.strip_prefix("Assets/") {
                entry.title = title.to_owned();
            }
            assets.entries.push(managed_item(&entry));
        }
    }
    let mut menus = vec![
        file,
        edit,
        play,
        WindowMenu::new(
            "menu-lighting",
            "Lighting",
            vec![
                item(
                    "bake-reflections",
                    "Bake Reflection Probes",
                    world_3d && world,
                    None,
                    true,
                ),
                item(
                    "bake-lighting",
                    "Bake Scene Lighting",
                    world_3d && world,
                    None,
                    true,
                ),
                Entry::Separator,
                item(
                    "create-lighting-profile",
                    "Create Bake Profile",
                    world_3d && editing,
                    None,
                    true,
                ),
                item(
                    "use-lighting-profile",
                    "Use Selected Bake Profile",
                    world_3d
                        && editing
                        && snapshot.assets.iter().any(|asset| {
                            asset.id == snapshot.selected_asset_id
                                && asset.kind == "LightingBakeProfile"
                        }),
                    None,
                    true,
                ),
                item(
                    "default-lighting-profile",
                    "Use Default Bake Profile",
                    world_3d && editing,
                    None,
                    true,
                ),
                Entry::Separator,
                {
                    let mut toggle = command(
                        "show-texel-density",
                        "Show Texel Density",
                        world_3d && editing,
                        None,
                        true,
                    );
                    toggle.checked = Some(snapshot.presentation.show_texel_density);
                    Entry::Item(toggle)
                },
            ],
        ),
        super::nodes::menu(snapshot, capabilities, authoring),
        assets,
        WindowMenu::new("menu-window", "Window", panels),
    ];
    let mut managed = WindowMenu::new("menu-managed", "Managed", Vec::new());
    if native {
        let declared = authoring
            .declarations
            .menus
            .iter()
            .chain(&authoring.declarations.asset_menus);
        super::declared::place(&mut menus, &mut managed, declared);
        if !managed.entries.is_empty() {
            menus.push(managed);
        }
    } else {
        // Slint always declares Managed, with each command's title; a
        // validator disables an item, and a declared chord is its shortcut.
        managed.entries = authoring
            .declarations
            .menus
            .iter()
            .map(managed_item)
            .collect();
        menus.push(managed);
    }
    menus
}

/// Window > Overlays: each declared overlay, checked while it is displayed,
/// as the open viewports hold them; `None` while none does.
fn overlays(authoring: &EditorAuthoring) -> Option<Entry> {
    let mut entries = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for overlay in &authoring.declarations.overlays {
        if !seen.insert(overlay.id.as_str()) {
            continue;
        }
        let mut item = WindowMenuItem::new(format!("overlay:{}", overlay.id), &overlay.title, true);
        item.checked = Some(overlay.displayed);
        entries.push(Entry::Item(item));
    }
    (!entries.is_empty())
        .then(|| Entry::Menu(WindowMenu::new("menu-overlays", "Overlays", entries)))
}

/// Slint drops a separator that opens or ends a menu or follows another
/// separator.
pub fn prune(menus: &mut [WindowMenu]) {
    for menu in menus {
        prune_entries(&mut menu.entries);
    }
}

fn prune_entries(entries: &mut Vec<Entry>) {
    let mut kept: Vec<Entry> = Vec::with_capacity(entries.len());
    for mut entry in entries.drain(..) {
        if let Entry::Menu(menu) = &mut entry {
            prune_entries(&mut menu.entries);
        }
        if matches!(entry, Entry::Separator)
            && kept
                .last()
                .is_none_or(|last| matches!(last, Entry::Separator))
        {
            continue;
        }
        kept.push(entry);
    }
    if matches!(kept.last(), Some(Entry::Separator)) {
        kept.pop();
    }
    *entries = kept;
}

/// A declared item: it runs `managed:<command>`, and its chord is its
/// shortcut.
pub(crate) fn managed_item(entry: &ManagedMenuEntry) -> Entry {
    let mut item = WindowMenuItem::new(
        format!("managed:{}", entry.command_id),
        &entry.title,
        entry.enabled,
    );
    item.shortcut = entry.shortcut.as_ref().map(shortcut);
    Entry::Item(item)
}

/// The window shortcut of a declared chord.
pub(crate) fn shortcut(chord: &ShortcutChord) -> WindowShortcut {
    WindowShortcut {
        key: chord.control_path(),
        primary: chord.primary,
        shift: chord.shift,
        alt: chord.alt,
    }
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
            item("quit", "Quit Acacia", true, Some(("KeyQ", false)), true),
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
