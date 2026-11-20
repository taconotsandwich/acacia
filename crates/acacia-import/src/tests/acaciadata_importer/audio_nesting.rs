//! What an event nests across the documents of a project, held to the rule the
//! runtime starts events by when any document of it imports.

use super::audio_project::Project;

fn event(instrument: &str) -> String {
    format!(
        "type = \"acacia.audio.audioevent\"\nname = \"e\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\n{instrument}"
    )
}

/// An event that nests the document `name`.
fn nesting(name: &str) -> String {
    event(&format!(
        "type = \"nested\"\nevent = \"project://assets/{name}\"\n"
    ))
}

fn programmer() -> String {
    event("type = \"programmer\"\nname = \"line\"\n")
}

/// `levels` documents `e00.acaciadata` on, each nesting the next, the last
/// with nothing below it.
fn chain(levels: usize) -> Vec<(String, String)> {
    (0..levels)
        .map(|level| {
            let text = if level + 1 == levels {
                programmer()
            } else {
                nesting(&format!("e{:02}.acaciadata", level + 1))
            };
            (format!("e{level:02}.acaciadata"), text)
        })
        .collect()
}

fn project(documents: &[(String, String)]) -> Project {
    Project::new(
        documents
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str())),
    )
}

#[test]
fn a_cycle_across_documents_is_refused_when_any_of_them_imports() {
    let a = nesting("b.acaciadata");
    let b = nesting("a.acaciadata");
    let mut project = Project::new([("a.acaciadata", a.as_str()), ("b.acaciadata", b.as_str())]);
    for (name, cycle) in [
        (
            "a.acaciadata",
            "project://assets/a.acaciadata starts project://assets/b.acaciadata starts project://assets/a.acaciadata",
        ),
        (
            "b.acaciadata",
            "project://assets/b.acaciadata starts project://assets/a.acaciadata starts project://assets/b.acaciadata",
        ),
    ] {
        let error = project.import(name).unwrap_err();
        assert_eq!(error.import_field(), Some("instrument"), "{error}");
        let message = error.to_string();
        assert!(
            message.contains(&format!(
                "event reference cycle or depth greater than sixteen: {cycle}"
            )),
            "{message}"
        );
    }
}

#[test]
fn an_event_that_starts_a_cycle_below_it_is_refused() {
    let top = nesting("a.acaciadata");
    let a = nesting("b.acaciadata");
    let b = nesting("a.acaciadata");
    let project = Project::new([
        ("top.acaciadata", top.as_str()),
        ("a.acaciadata", a.as_str()),
        ("b.acaciadata", b.as_str()),
    ]);
    let error = project.analyze("top.acaciadata").unwrap_err().to_string();
    assert!(error.contains("event reference cycle"), "{error}");
}

#[test]
fn the_deepest_nesting_the_runtime_plays_imports_and_one_level_more_does_not() {
    let documents = chain(17);
    let mut project = project(&documents);
    project.import_all_but("e00.acaciadata");
    project.import("e01.acaciadata").unwrap();
    let error = project.import("e00.acaciadata").unwrap_err();
    assert_eq!(error.import_field(), Some("instrument"), "{error}");
    let message = error.to_string();
    assert!(
        message.contains(
            "event reference cycle or depth greater than sixteen: project://assets/e00.acaciadata nests 17 levels of events"
        ),
        "{message}"
    );
}

#[test]
fn the_sources_of_every_event_nested_below_are_inputs_of_the_import() {
    let documents = chain(4);
    let project = project(&documents);
    let analysis = project.analyze("e00.acaciadata").unwrap();
    let inputs =
        ["e01.acaciadata", "e02.acaciadata", "e03.acaciadata"].map(|name| project.path(name));
    assert_eq!(analysis.source_inputs(), inputs);
    assert!(analysis.claimed_sources().is_empty());

    // The last nests nothing, so it reads no other source.
    let analysis = project.analyze("e03.acaciadata").unwrap();
    assert!(analysis.source_inputs().is_empty());
}

#[test]
fn a_transition_or_a_stop_nests_nothing() {
    let transition = format!(
        "{}\n[[timeline.transitions]]\nname = \"over\"\n\n[timeline.transitions.destination]\ntype = \"event\"\nevent = \"project://assets/stop.acaciadata\"\n",
        programmer()
    );
    let stop = event(
        "type = \"command\"\n\n[instrument.command]\ntype = \"stop_event\"\nevent = \"project://assets/over.acaciadata\"\n",
    );
    let project = Project::new([
        ("over.acaciadata", transition.as_str()),
        ("stop.acaciadata", stop.as_str()),
    ]);
    for name in ["over.acaciadata", "stop.acaciadata"] {
        let analysis = project.analyze(name).unwrap();
        assert!(analysis.source_inputs().is_empty(), "{name}");
    }
}
