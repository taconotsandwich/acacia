//! What a merge writes: the files' own text, and every disagreement marked.

use super::*;

const ROOT: &str = "00000000-0000-0000-0000-000000000030";
const LAMP: &str = "00000000-0000-0000-0000-000000000020";
const DOOR: &str = "00000000-0000-0000-0000-000000000010";

/// A hand-written file: comments, a node order that is not the ids', and its
/// own spelling of values.
fn scene() -> String {
    format!(
        r#"# The hall of the château.
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Hall"
format_version = {NODE_FORMAT}

[[node]]
id = "{ROOT}"
name = "Root"
dimension = "general"

# Lit from the start.
[[node]]
id = "{LAMP}"
name = "Lamp"
parent = "{ROOT}"
dimension = "general"

[node.components.Light]
range = 10.50 # metres
color = [ 1.0, 0.9, 0.8 ]

[node.components.Light.__acacia]
enabled = false

[[node]]
id = "{DOOR}"
name = "Door"
parent = "{ROOT}"
dimension = "general"

[node.components.Door]
open = false
# The end.
"#
    )
}

/// `text` with its one `from` replaced.
fn edited(text: &str, from: &str, to: &str) -> String {
    assert_eq!(text.matches(from).count(), 1, "{from:?} in {text}");
    text.replace(from, to)
}

fn node(id: &str, name: &str, parent: &str) -> String {
    format!("\n[[node]]\nid = \"{id}\"\nname = \"{name}\"\nparent = \"{parent}\"\ndimension = \"general\"\n")
}

/// `text` without the node `id` and the comments above it.
fn without_node(text: &str, id: &str) -> String {
    let mut document = Document::read(text).unwrap();
    let count = document.parts.len();
    document.parts.retain(|(key, _)| *key != Key::Node(id.parse().unwrap()));
    assert_eq!(document.parts.len() + 1, count);
    let text: String = document.parts.iter().map(|(_, part)| part.text()).collect();
    text + &document.closing.text()
}

fn clean(base: &str, ours: &str, theirs: &str) -> String {
    match three_way_merge(base, ours, theirs) {
        MergeResult::Clean(text) => text,
        MergeResult::Conflict(text) => panic!("expected a clean merge, got:\n{text}"),
    }
}

fn conflicted(base: &str, ours: &str, theirs: &str) -> String {
    match three_way_merge(base, ours, theirs) {
        MergeResult::Conflict(text) => text,
        MergeResult::Clean(text) => panic!("expected a conflict, got:\n{text}"),
    }
}

/// The text with each conflict resolved to one side.
fn resolved(text: &str, take_ours: bool) -> String {
    let mut side = None;
    let mut kept = String::new();
    for line in text.split_inclusive('\n') {
        match line {
            "<<<<<<< ours\n" => side = Some(true),
            "=======\n" => side = Some(false),
            ">>>>>>> theirs\n" => side = None,
            _ if side.is_none_or(|ours| ours == take_ours) => kept.push_str(line),
            _ => {}
        }
    }
    kept
}

#[test]
fn a_side_without_changes_takes_the_others_text_as_it_is() {
    let base = scene();
    let changed = edited(&base, "open = false", "open = true # for the party");
    assert_eq!(clean(&base, &base, &base), base);
    assert_eq!(clean(&base, &changed, &base), changed);
    assert_eq!(clean(&base, &base, &changed), changed);
    assert_eq!(clean(&base, &changed, &changed), changed);
}

#[test]
fn both_sides_changes_to_one_component_land_in_the_text_around_them() {
    let base = scene();
    let ours = edited(&base, "range = 10.50 # metres", "range = 12.0 # metres");
    let theirs = edited(&base, "color = [ 1.0, 0.9, 0.8 ]", "color = [ 1.0, 1.0, 1.0 ]");
    let both = edited(&ours, "color = [ 1.0, 0.9, 0.8 ]", "color = [ 1.0, 1.0, 1.0 ]");
    assert_eq!(clean(&base, &ours, &theirs), both);
}

#[test]
fn a_comment_and_the_value_under_it_change_independently() {
    let base = scene();
    let ours = edited(&base, "# metres", "# in metres");
    let theirs = edited(&base, "range = 10.50", "range = 12.0");
    assert_eq!(
        clean(&base, &ours, &theirs),
        edited(&base, "range = 10.50 # metres", "range = 12.0 # in metres")
    );

    let ours = edited(&base, "# Lit from the start.", "# Lit at dusk.");
    let theirs = edited(&base, "# Lit from the start.", "# Broken.");
    let text = conflicted(&base, &ours, &theirs);
    assert_eq!(resolved(&text, true), ours);
    assert_eq!(resolved(&text, false), theirs);
}

#[test]
fn spelling_a_value_another_way_is_not_a_change() {
    let base = scene();
    let ours = edited(&base, "range = 10.50 # metres", "range = 10.5 # metres");
    let theirs = edited(&base, "range = 10.50 # metres", "range = 12.0 # metres");
    assert_eq!(clean(&base, &ours, &theirs), theirs);
    assert_eq!(clean(&base, &ours, &base), ours);
}

#[test]
fn a_value_both_sides_changed_or_added_shows_both() {
    let base = scene();
    let ours = edited(&base, "open = false", "open = true\nangle = 90.0");
    let theirs = edited(&base, "open = false", "open = false\nangle = 45.0");
    let text = conflicted(&base, &ours, &theirs);
    assert!(
        text.contains("open = true\n<<<<<<< ours\nangle = 90.0\n=======\nangle = 45.0\n>>>>>>> theirs\n"),
        "{text}"
    );
    assert_eq!(resolved(&text, true), ours);
}

#[test]
fn a_header_field_both_sides_changed_is_a_conflict() {
    let base = scene();
    let ours = edited(&base, "name = \"Hall\"", "name = \"Great hall\"");
    let theirs = edited(&base, "name = \"Hall\"", "name = \"Ballroom\"");
    let text = conflicted(&base, &ours, &theirs);
    assert_eq!(resolved(&text, true), ours);
    assert_eq!(resolved(&text, false), theirs);
}

#[test]
fn a_key_one_side_removed_and_the_other_changed_is_a_conflict() {
    let base = scene();
    let changed = edited(&base, "range = 10.50 # metres", "range = 12.0 # metres");
    let removed = edited(&base, "range = 10.50 # metres\n", "");
    let text = conflicted(&base, &changed, &removed);
    assert_eq!(resolved(&text, true), changed);
    assert_eq!(resolved(&text, false), removed);
    let text = conflicted(&base, &removed, &changed);
    assert_eq!(resolved(&text, true), removed);
    assert_eq!(resolved(&text, false), changed);
    assert_eq!(clean(&base, &removed, &base), removed);
    assert_eq!(clean(&base, &base, &removed), removed);
}

#[test]
fn a_removed_component_the_other_side_changed_comes_back_whole() {
    let base = scene();
    let light = "\n[node.components.Light]\nrange = 10.50 # metres\ncolor = [ 1.0, 0.9, 0.8 ]\n\
                 \n[node.components.Light.__acacia]\nenabled = false\n";
    let removed = edited(&base, light, "");
    let enabled = edited(&base, "enabled = false", "enabled = true");
    let text = conflicted(&base, &removed, &enabled);
    assert_eq!(resolved(&text, true), removed);
    assert_eq!(resolved(&text, false), enabled);
}

#[test]
fn added_nodes_follow_the_node_they_were_added_after() {
    let base = scene();
    let lamp = "enabled = false\n";
    let ours_node = node("00000000-0000-0000-0000-000000000040", "Chair", ROOT);
    let theirs_node = node("00000000-0000-0000-0000-000000000005", "Table", LAMP);
    let ours = edited(&base, "open = false\n", &format!("open = false\n{ours_node}"));
    let theirs = edited(&base, lamp, &format!("{lamp}{theirs_node}"));
    assert_eq!(
        clean(&base, &ours, &theirs),
        edited(&ours, lamp, &format!("{lamp}{theirs_node}"))
    );
}

#[test]
fn a_node_the_other_side_put_nodes_under_is_not_removed_quietly() {
    let base = scene() + &node("00000000-0000-0000-0000-000000000011", "Handle", DOOR);
    let removed = without_node(&without_node(&base, DOOR), "00000000-0000-0000-0000-000000000011");
    let added = base.clone()
        + &node(
            "00000000-0000-0000-0000-000000000012",
            "Key",
            "00000000-0000-0000-0000-000000000011",
        );
    for (ours, theirs, kept_is_ours) in [(&added, &removed, true), (&removed, &added, false)] {
        let text = conflicted(&base, ours, theirs);
        assert_eq!(resolved(&text, kept_is_ours), added);
    }
    assert_eq!(clean(&base, &removed, &base), removed);
}

#[test]
fn an_order_only_one_side_changed_is_kept() {
    let base = scene();
    let door = node(DOOR, "Door", ROOT) + "\n[node.components.Door]\nopen = false\n";
    let moved = edited(&base, &door, "");
    let moved = edited(
        &moved,
        "\n# Lit from the start.",
        &format!("{door}\n# Lit from the start."),
    );
    let renamed = |text: &str| edited(text, "name = \"Hall\"", "name = \"Great hall\"");
    assert_eq!(clean(&base, &renamed(&base), &moved), renamed(&moved));
    assert_eq!(clean(&base, &moved, &renamed(&base)), renamed(&moved));
}

#[test]
fn siblings_both_sides_moved_differently_are_a_conflict_unless_their_order_says_it() {
    let list = |nodes: [(u128, i32); 3]| {
        let node = |(id, order)| {
            let id = uuid(id);
            format!("\n[[node]]\nid = \"{id}\"\nname = \"Node\"\norder = {order}\ndimension = \"general\"\n")
        };
        make_tree("List", &[]) + &nodes.map(node).concat()
    };
    let (ours, theirs) = (list([(2, 0), (1, 0), (3, 0)]), list([(1, 0), (3, 0), (2, 0)]));
    let text = conflicted(&list([(1, 0), (2, 0), (3, 0)]), &ours, &theirs);
    assert_eq!(resolved(&text, true), ours);
    assert_eq!(resolved(&text, false), theirs);

    let ours = list([(2, 20), (1, 10), (3, 30)]);
    let theirs = list([(1, 10), (3, 30), (2, 20)]);
    assert_eq!(clean(&list([(1, 10), (2, 20), (3, 30)]), &ours, &theirs), ours);
}

#[test]
fn an_array_of_tables_is_one_value() {
    let rows = |rows: &[(&str, i32)]| {
        let rows = rows.iter().map(|(name, count)| {
            format!(
                "\n[[node.components.Bag.Items]]\nname = \"{name}\"\n\n\
                 [node.components.Bag.Items.stack]\ncount = {count}\n"
            )
        });
        scene() + "\n[node.components.Bag]\nsize = 4\n" + &rows.collect::<String>()
    };
    let base = rows(&[("rope", 1), ("torch", 2)]);
    let ours = rows(&[("lamp", 1), ("rope", 1), ("torch", 2)]);
    let theirs = rows(&[("rope", 1), ("torch", 5)]);
    assert_eq!(clean(&base, &ours, &base), ours);
    assert_eq!(
        clean(&base, &edited(&base, "size = 4", "size = 8"), &theirs),
        edited(&theirs, "size = 4", "size = 8")
    );
    let text = conflicted(&base, &ours, &theirs);
    assert_eq!(resolved(&text, true), ours);
    assert_eq!(resolved(&text, false), theirs);
}

#[test]
fn a_table_one_side_wrote_inline_still_lands_in_a_valid_file() {
    let base = scene();
    let inline = edited(
        &base,
        "\n[node.components.Door]\nopen = false\n",
        "components.Door = { open = false }\n",
    );
    assert_eq!(clean(&base, &base, &inline), inline);
    let opened = edited(&base, "open = false", "open = true");
    let text = conflicted(&base, &opened, &inline);
    assert!(text.contains("[node.components.Door]\nopen = true\n"), "{text}");
    assert!(text.contains("components.Door = { open = false }\n"), "{text}");
}

#[test]
fn a_file_both_sides_added_merges_against_nothing() {
    let ours = scene();
    let chair = node("00000000-0000-0000-0000-000000000040", "Chair", ROOT);
    let theirs = edited(&ours, "name = \"Hall\"", "name = \"Ballroom\"");
    let theirs = edited(&theirs, "\n# Lit from the start.", &(chair + "\n# Lit from the start."));
    assert_eq!(clean("", &ours, &ours), ours);
    let text = conflicted("", &ours, &theirs);
    assert!(
        text.contains("<<<<<<< ours\nname = \"Hall\"\n=======\nname = \"Ballroom\"\n>>>>>>> theirs\n"),
        "{text}"
    );
    assert_eq!(resolved(&text, false), theirs);
}

#[test]
fn a_file_that_cannot_be_read_or_put_together_shows_both_versions_whole() {
    let base = scene();
    let broken = edited(&base, "open = false\n", "open = \n");
    for (base, ours, theirs) in [
        (&base, &broken, &base),
        (&base, &base, &broken),
        (&broken, &base, &base),
    ] {
        let text = conflicted(base, ours, theirs);
        assert_eq!(text, format!("<<<<<<< ours\n{ours}=======\n{theirs}>>>>>>> theirs\n"));
    }

    let under = |child: &str, parent: &str| {
        let name = if child == DOOR { "Door" } else { "Lamp" };
        edited(
            &base,
            &format!("name = \"{name}\"\nparent = \"{ROOT}\""),
            &format!("name = \"{name}\"\nparent = \"{parent}\""),
        )
    };
    let (ours, theirs) = (under(DOOR, LAMP), under(LAMP, DOOR));
    let merged = three_way_merge(&base, &ours, &theirs);
    assert_eq!(
        merged,
        MergeResult::Conflict(format!("<<<<<<< ours\n{ours}=======\n{theirs}>>>>>>> theirs\n"))
    );
}

#[test]
fn a_last_line_without_an_end_does_not_run_into_a_marker_or_the_next_part() {
    let base = edited(&scene(), "# The end.\n", "");
    let base = base.trim_end();
    let theirs = format!(
        "{base}\n{}",
        node("00000000-0000-0000-0000-000000000040", "Chair", ROOT)
    );
    assert_eq!(clean(base, base, &theirs), theirs);
    let ours = edited(base, "open = false", "open = true");
    let closed = edited(base, "open = false", "open = \"no\"");
    let text = conflicted(base, &ours, &closed);
    assert!(
        text.ends_with("<<<<<<< ours\nopen = true\n=======\nopen = \"no\"\n>>>>>>> theirs\n"),
        "{text}"
    );
}
