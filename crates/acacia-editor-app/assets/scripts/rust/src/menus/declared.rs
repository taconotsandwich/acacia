use acacia_editor_host::managed_editor::presentation::ManagedMenuEntry;
use acacia_window::{WindowMenu, WindowMenuEntry as Entry};

use std::collections::BTreeSet;

use super::model::managed_item;

/// The id prefix of a menu a declared path opened.
const DECLARED: &str = "menu-declared:";

/// Each declared item goes where its path says: `Probe/Run` is Run in a
/// Probe menu, `Assets/Tools/Run` is Run in Assets > Tools. A first segment
/// naming no menu of the bar opens a new one before Window, and a middle
/// segment naming no submenu opens one there. A path of one segment stays in
/// Managed. A built-in menu's own entries end with a separator before the
/// first declared one.
pub(super) fn place<'a>(
    menus: &mut Vec<WindowMenu>,
    managed: &mut WindowMenu,
    declared: impl Iterator<Item = &'a ManagedMenuEntry>,
) {
    let mut separated = BTreeSet::new();
    for entry in declared {
        let segments: Vec<&str> = entry
            .title
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect();
        let Some((label, [top, path @ ..])) = segments.split_last() else {
            managed.entries.push(managed_item(entry));
            continue;
        };
        let index = menus
            .iter()
            .position(|menu| menu.label == *top)
            .unwrap_or_else(|| {
                let window = menus
                    .iter()
                    .position(|menu| menu.id == "menu-window")
                    .unwrap_or(menus.len());
                menus.insert(window, declared_menu(top, top));
                window
            });
        let mut menu = &mut menus[index];
        let mut prefix = (*top).to_owned();
        for segment in path {
            prefix = format!("{prefix}/{segment}");
            let position = match menu
                .entries
                .iter()
                .position(|entry| matches!(entry, Entry::Menu(menu) if menu.label == *segment))
            {
                Some(position) => position,
                None => {
                    let submenu = Entry::Menu(declared_menu(&prefix, segment));
                    append(menu, submenu, &mut separated);
                    menu.entries.len() - 1
                }
            };
            let Entry::Menu(submenu) = &mut menu.entries[position] else {
                unreachable!("the position holds a submenu");
            };
            menu = submenu;
        }
        let mut entry = entry.clone();
        entry.title = (*label).to_owned();
        append(menu, managed_item(&entry), &mut separated);
    }
}

fn declared_menu(path: &str, label: &str) -> WindowMenu {
    WindowMenu::new(format!("{DECLARED}{path}"), label, Vec::new())
}

fn append(menu: &mut WindowMenu, entry: Entry, separated: &mut BTreeSet<String>) {
    if !menu.id.starts_with(DECLARED) && separated.insert(menu.id.clone()) {
        menu.entries.push(Entry::Separator);
    }
    menu.entries.push(entry);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(title: &str) -> ManagedMenuEntry {
        ManagedMenuEntry {
            title: title.into(),
            command_id: title.to_lowercase().replace([' ', '/'], "."),
            unavailable: None,
            enabled: true,
            shortcut: None,
        }
    }

    fn bar() -> Vec<WindowMenu> {
        let item = |id: &str| Entry::Item(acacia_window::WindowMenuItem::new(id, id, true));
        vec![
            WindowMenu::new("menu-file", "File", vec![item("open")]),
            WindowMenu::new(
                "menu-assets",
                "Assets",
                vec![Entry::Menu(WindowMenu::new(
                    "menu-asset-create",
                    "Create",
                    vec![item("create-material")],
                ))],
            ),
            WindowMenu::new("menu-window", "Window", vec![item("reset-layout")]),
        ]
    }

    /// Each menu as `label: entries`, a submenu as `label[entries]`.
    fn outline(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| match entry {
                Entry::Item(item) => format!("{}={}", item.label, item.id),
                Entry::Menu(menu) => {
                    format!("{}[{}]", menu.label, outline(&menu.entries).join(", "))
                }
                Entry::Separator => "-".into(),
                Entry::System(_) => "system".into(),
            })
            .collect()
    }

    fn placed(titles: &[&str]) -> (Vec<WindowMenu>, WindowMenu) {
        let entries: Vec<_> = titles.iter().map(|title| declared(title)).collect();
        let mut menus = bar();
        let mut managed = WindowMenu::new("menu-managed", "Managed", Vec::new());
        place(&mut menus, &mut managed, entries.iter());
        (menus, managed)
    }

    #[test]
    fn a_new_first_segment_opens_a_menu_before_window() {
        let (menus, managed) = placed(&["Probe/Native command", "Probe/CSharp command"]);

        let labels: Vec<_> = menus.iter().map(|menu| menu.label.as_str()).collect();
        assert_eq!(labels, ["File", "Assets", "Probe", "Window"]);
        assert_eq!(menus[2].id, "menu-declared:Probe");
        assert_eq!(
            outline(&menus[2].entries),
            [
                "Native command=managed:probe.native.command",
                "CSharp command=managed:probe.csharp.command",
            ]
        );
        assert!(managed.entries.is_empty());
    }

    #[test]
    fn a_built_in_menu_takes_its_items_after_a_separator() {
        let (menus, _) = placed(&["Window/Probe", "Window/Other"]);

        assert_eq!(
            outline(&menus[2].entries),
            [
                "reset-layout=reset-layout",
                "-",
                "Probe=managed:window.probe",
                "Other=managed:window.other",
            ]
        );
    }

    #[test]
    fn middle_segments_nest_and_join_existing_submenus() {
        let (menus, _) = placed(&[
            "Tools/Bake/Lights",
            "Tools/Bake/Probes",
            "Assets/Create/Noise",
        ]);

        assert_eq!(
            outline(&menus[2].entries),
            ["Bake[Lights=managed:tools.bake.lights, Probes=managed:tools.bake.probes]"]
        );
        let Entry::Menu(bake) = &menus[2].entries[0] else {
            panic!("Bake is a submenu");
        };
        assert_eq!(bake.id, "menu-declared:Tools/Bake");
        assert_eq!(
            outline(&menus[1].entries),
            ["Create[create-material=create-material, -, Noise=managed:assets.create.noise]"]
        );
    }

    #[test]
    fn a_single_segment_stays_in_managed() {
        let (menus, managed) = placed(&["Rebuild", "/Rebuild/"]);

        assert_eq!(menus.len(), 3);
        assert_eq!(
            outline(&managed.entries),
            ["Rebuild=managed:rebuild", "/Rebuild/=managed:.rebuild."]
        );
    }
}
