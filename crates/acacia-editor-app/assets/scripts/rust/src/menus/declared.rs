use acacia_editor_host::managed_editor::presentation::ManagedMenuEntry;
use acacia_window::{WindowMenu, WindowMenuEntry as Entry};

use std::collections::BTreeSet;

use super::model::{BAR_SLOTS, SUBMENU_SLOTS, managed_item};

/// The id prefix of a menu a declared path opened.
const DECLARED: &str = "menu-declared:";

/// Each declared item goes where its path says: `Probe/Run` is Run in a
/// Probe menu, `Assets/Tools/Run` is Run in Assets > Tools. A first segment
/// naming no menu of the bar opens a new one before Window, and a middle
/// segment naming no submenu opens one there. A path of one segment stays in
/// Managed, which a first segment can name too. A built-in menu's own entries
/// end with a separator before the first declared one; Managed has none.
pub(super) fn place<'a>(
    menus: &mut Vec<WindowMenu>,
    managed: &mut WindowMenu,
    declared: impl Iterator<Item = &'a ManagedMenuEntry>,
) {
    let mut separated = BTreeSet::from([managed.id.clone()]);
    for entry in declared {
        let segments: Vec<&str> = entry.title.split('/').filter(|segment| !segment.is_empty()).collect();
        let Some((label, [top, path @ ..])) = segments.split_last() else {
            managed.entries.push(managed_item(entry));
            continue;
        };
        let mut menu = if *top == managed.label {
            &mut *managed
        } else {
            let index = menus.iter().position(|menu| menu.label == *top).unwrap_or_else(|| {
                let window = menus
                    .iter()
                    .position(|menu| menu.id == "menu-window")
                    .unwrap_or(menus.len());
                menus.insert(window, declared_menu(top, top));
                window
            });
            &mut menus[index]
        };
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

/// The window's own bar shows a menu only through a popup its document
/// holds, so each menu [`place`] opened takes a slot: one of [`BAR_SLOTS`] on
/// the bar, one of [`SUBMENU_SLOTS`] inside another menu, in bar order with
/// Managed last. A menu left without a slot gives its items to Managed, each
/// titled with its full path.
pub(super) fn slot(menus: &mut Vec<WindowMenu>, managed: &mut WindowMenu) {
    let mut bar = BAR_SLOTS.into_iter();
    let mut submenus = SUBMENU_SLOTS.into_iter();
    menus.retain_mut(|menu| {
        if !take_slot(menu, &mut bar, managed) {
            return false;
        }
        slot_entries(&mut menu.entries, &mut submenus, managed);
        true
    });
    let mut entries = std::mem::take(&mut managed.entries);
    slot_entries(&mut entries, &mut submenus, managed);
    entries.append(&mut managed.entries);
    managed.entries = entries;
}

fn slot_entries(entries: &mut Vec<Entry>, slots: &mut impl Iterator<Item = &'static str>, managed: &mut WindowMenu) {
    entries.retain_mut(|entry| {
        let Entry::Menu(menu) = entry else {
            return true;
        };
        if !take_slot(menu, slots, managed) {
            return false;
        }
        slot_entries(&mut menu.entries, slots, managed);
        true
    });
}

/// Gives a declared `menu` the next slot; false when none is left and its
/// items went to Managed. A built-in menu keeps its own popup.
fn take_slot(menu: &mut WindowMenu, slots: &mut impl Iterator<Item = &'static str>, managed: &mut WindowMenu) -> bool {
    let Some(path) = menu.id.strip_prefix(DECLARED).map(str::to_owned) else {
        return true;
    };
    match slots.next() {
        Some(slot) => {
            menu.id = slot.to_owned();
            true
        }
        None => {
            flatten(&path, menu, managed);
            false
        }
    }
}

/// Each item under the declared `menu` at `path`, in Managed with its full
/// path as its label.
fn flatten(path: &str, menu: &WindowMenu, managed: &mut WindowMenu) {
    for entry in &menu.entries {
        match entry {
            Entry::Item(item) => {
                let mut item = item.clone();
                item.label = format!("{path}/{}", item.label);
                managed.entries.push(Entry::Item(item));
            }
            Entry::Menu(submenu) => {
                flatten(&format!("{path}/{}", submenu.label), submenu, managed);
            }
            Entry::Separator | Entry::System(_) => {}
        }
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
            extensions: Vec::new(),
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
        let (menus, _) = placed(&["Tools/Bake/Lights", "Tools/Bake/Probes", "Assets/Create/Noise"]);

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

    #[test]
    fn a_first_segment_naming_managed_puts_its_items_there() {
        let (menus, managed) = placed(&["Managed/Show Info", "Rebuild", "Managed/Tools/Clean"]);

        let labels: Vec<_> = menus.iter().map(|menu| menu.label.as_str()).collect();
        assert_eq!(labels, ["File", "Assets", "Window"]);
        assert_eq!(
            outline(&managed.entries),
            [
                "Show Info=managed:managed.show.info",
                "Rebuild=managed:rebuild",
                "Tools[Clean=managed:managed.tools.clean]",
            ]
        );
    }

    fn slotted(titles: &[&str]) -> (Vec<WindowMenu>, WindowMenu) {
        let (mut menus, mut managed) = placed(titles);
        slot(&mut menus, &mut managed);
        (menus, managed)
    }

    #[test]
    fn the_window_bar_gives_each_declared_menu_a_slot_in_bar_order() {
        let (menus, managed) = slotted(&["Probe/Run", "Tools/Bake/Lights", "Assets/Create/Noise"]);

        let ids: Vec<_> = menus.iter().map(|menu| menu.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "menu-file",
                "menu-assets",
                "menu-declared-bar-0",
                "menu-declared-bar-1",
                "menu-window",
            ]
        );
        assert_eq!(outline(&menus[2].entries), ["Run=managed:probe.run"]);
        let Entry::Menu(bake) = &menus[3].entries[0] else {
            panic!("Bake is a submenu");
        };
        assert_eq!(bake.id, "menu-declared-sub-0");
        let Entry::Menu(create) = &menus[1].entries[0] else {
            panic!("Create is a submenu");
        };
        assert_eq!(create.id, "menu-asset-create");
        assert!(managed.entries.is_empty());
    }

    #[test]
    fn a_submenu_of_managed_takes_a_slot_too() {
        let (_, managed) = slotted(&["Managed/Tools/Clean", "Assets/Tools/Run"]);

        let Entry::Menu(tools) = &managed.entries[0] else {
            panic!("Tools is a submenu");
        };
        assert_eq!(tools.id, "menu-declared-sub-1");
        assert_eq!(outline(&tools.entries), ["Clean=managed:managed.tools.clean"]);

        let mut titles: Vec<String> = (0..8).map(|index| format!("A/S{index}/Run")).collect();
        titles.push("Managed/Tools/Clean".into());
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let (_, managed) = slotted(&titles);
        assert_eq!(
            outline(&managed.entries),
            ["Managed/Tools/Clean=managed:managed.tools.clean"]
        );
    }

    #[test]
    fn a_declared_menu_past_the_slots_gives_its_items_to_managed() {
        let mut titles: Vec<String> = ["A", "B", "C", "D", "E"]
            .iter()
            .map(|top| format!("{top}/Run"))
            .collect();
        titles.extend((0..9).map(|index| format!("A/S{index}/Run")));
        titles.push("A/S8/Nested/Run".into());
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();

        let (menus, managed) = slotted(&titles);

        let labels: Vec<_> = menus.iter().map(|menu| menu.label.as_str()).collect();
        assert_eq!(labels, ["File", "Assets", "A", "B", "C", "D", "Window"]);
        let Entry::Menu(last) = menus[2].entries.last().unwrap() else {
            panic!("A ends with a submenu");
        };
        assert_eq!((last.label.as_str(), last.id.as_str()), ("S7", "menu-declared-sub-7"));
        assert_eq!(
            outline(&managed.entries),
            [
                "A/S8/Run=managed:a.s8.run",
                "A/S8/Nested/Run=managed:a.s8.nested.run",
                "E/Run=managed:e.run",
            ]
        );
    }
}
