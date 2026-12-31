//! The Game Sync manager's project view: what is listed, searched and resolved, what
//! is wrong across documents, and which renames and scopes it refuses.

use acacia_audio::engine::Validate;
use acacia_audio::{AudioEventParameterFlags, EventCommand};
use acacia_audio_event_model::dialogue::DIALOGUE_WILDCARD;

use super::catalog::{SyncKind, check_rename, check_scope, index, project_problems, resolve, set_scope};
use super::manager::ManagerForm;
use super::names::SyncTarget;
use super::names_tests::{
    GROUP, command, continuous, event_with, group, labeled, parameter, project, stingers, switch,
};
use super::tests::event;
use acacia_audio_session_editor::catalog::ProjectDocuments;
use acacia_audio_session_editor::document::MIXER_SETTINGS_PATH;

fn listed_project() -> ProjectDocuments {
    let mut scored = event_with(vec![
        continuous("speed", 1.0, AudioEventParameterFlags::GLOBAL),
        labeled("surface", &["grass", "wood"]),
    ]);
    scored.instrument = switch("surface", &["grass", "wood"]);
    scored.timeline.stingers = stingers("hit");
    let mut undeclared = event();
    undeclared.instrument = command(EventCommand::SetGlobalParameter {
        parameter: "volume_up".to_string(),
        value: 1.0,
    });
    let mut documents = project(vec![
        ("assets/scored.acaciadata", scored),
        (
            "assets/runner.acaciadata",
            event_with(vec![continuous("speed", 1.0, AudioEventParameterFlags::GLOBAL)]),
        ),
        ("assets/undeclared.acaciadata", undeclared),
    ]);
    documents
        .state_groups
        .push(("assets/combat.acaciadata".to_string(), group()));
    documents
}

#[test]
fn the_index_holds_every_kind_with_its_scope_and_uses() {
    let documents = listed_project();
    let entries = index(&documents);
    let entry = |kind, name: &str| {
        entries
            .iter()
            .find(|entry| entry.kind == kind && entry.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
    };

    let speed = entry(SyncKind::Rtpc, "speed");
    assert_eq!(speed.scope, "global");
    assert_eq!(speed.uses.len(), 2);
    assert_eq!(speed.uses[1].path, "assets/runner.acaciadata");

    let surface = entry(SyncKind::Switch, "surface");
    assert_eq!(surface.scope, "instance");
    assert_eq!(surface.values, ["grass", "wood"]);
    assert_eq!(surface.uses.len(), 2);

    assert_eq!(entry(SyncKind::Rtpc, "volume_up").scope, "undeclared");
    assert_eq!(entry(SyncKind::Rtpc, "Distance").scope, "built-in");
    assert_eq!(entry(SyncKind::Rtpc, "Distance").uses.len(), 0);
    assert_eq!(entry(SyncKind::Trigger, "hit").uses.len(), 1);
    let combat = entry(SyncKind::State, "combat");
    assert_eq!(combat.values, ["calm", "alert"]);
    assert_eq!(combat.uses.len(), 1);
}

#[test]
fn a_switch_is_a_name_used_as_one_even_undeclared() {
    let mut used = event();
    used.instrument = switch("surface", &["grass"]);
    let entries = index(&project(vec![("a.acaciadata", used)]));
    let surface = entries.iter().find(|e| e.name == "surface").unwrap();
    assert_eq!(surface.kind, SyncKind::Switch);
    assert_eq!(surface.scope, "undeclared");
    assert_eq!(surface.values, ["grass"]);
}

#[test]
fn the_form_lists_searches_and_shows_uses() {
    let documents = listed_project();
    let entries = index(&documents);
    let list = |form: &ManagerForm| form.list(&entries).unwrap();

    let all = list(&ManagerForm::default());
    assert!(all.contains("rtpc speed (global), 2 uses"), "{all}");
    assert!(all.contains("switch surface (instance): grass, wood, 2 uses"), "{all}");
    assert!(all.contains("state combat: calm, alert, 1 use"), "{all}");
    assert!(all.contains("trigger hit, 1 use"), "{all}");
    assert!(all.contains("rtpc Distance (built-in), 0 uses"), "{all}");

    let triggers = ManagerForm {
        kind: "trigger".to_string(),
        ..ManagerForm::default()
    };
    assert_eq!(list(&triggers), "trigger hit, 1 use");
    let wrong = ManagerForm {
        kind: "volume".to_string(),
        ..ManagerForm::default()
    };
    assert!(wrong.list(&entries).unwrap_err().contains("is not a kind"));

    // A search finds by name, by value, by document and by field.
    for (search, finds, misses) in [
        ("SPEED", "rtpc speed", "trigger hit"),
        ("wood", "switch surface", "rtpc speed"),
        ("runner", "rtpc speed", "trigger hit"),
        ("stingers", "trigger hit", "rtpc speed"),
    ] {
        let form = ManagerForm {
            search: search.to_string(),
            ..ManagerForm::default()
        };
        let found = list(&form);
        assert!(found.contains(finds), "{search}: {found}");
        assert!(!found.contains(misses), "{search}: {found}");
    }

    let form = ManagerForm {
        name: "speed".to_string(),
        ..ManagerForm::default()
    };
    assert_eq!(
        form.usage(&documents, &entries),
        "assets/scored.acaciadata: parameters[0].name\nassets/runner.acaciadata: parameters[0].name"
    );
    let form = ManagerForm {
        name: "combat".to_string(),
        value: "alert".to_string(),
        ..ManagerForm::default()
    };
    assert!(
        form.usage(&documents, &entries)
            .contains("assets/combat.acaciadata: states[1].name")
    );
    let form = ManagerForm {
        name: "nothing".to_string(),
        ..ManagerForm::default()
    };
    assert_eq!(form.usage(&documents, &entries), "No game sync is named 'nothing'.");
    assert_eq!(ManagerForm::default().usage(&documents, &entries), "");
    let form = ManagerForm {
        name: "Distance".to_string(),
        ..ManagerForm::default()
    };
    assert_eq!(form.usage(&documents, &entries), "No document uses 'Distance'.");
}

#[test]
fn a_name_of_two_kinds_needs_a_kind() {
    let mut documents = listed_project();
    documents.state_groups[0].1.name = "hit".to_string();
    let entries = index(&documents);
    let refused = resolve(&entries, None, "hit", "").unwrap_err();
    assert!(refused.contains("choose a kind"), "{refused}");
    assert_eq!(
        resolve(&entries, Some(SyncKind::Trigger), "hit", ""),
        Ok(SyncTarget::Trigger("hit".to_string()))
    );
    assert_eq!(
        resolve(&entries, Some(SyncKind::State), "hit", ""),
        Ok(SyncTarget::StateGroup("hit".to_string()))
    );
    assert_eq!(
        resolve(&entries, Some(SyncKind::State), "hit", "alert"),
        Ok(SyncTarget::State {
            group: "hit".to_string(),
            state: "alert".to_string()
        })
    );
    assert_eq!(resolve(&entries, None, "surface", ""), Ok(parameter("surface")));
    assert_eq!(
        resolve(&entries, None, "surface", "wood"),
        Ok(SyncTarget::Label {
            parameter: "surface".to_string(),
            label: "wood".to_string()
        })
    );
    for (kind, name, value, reason) in [
        (None, "none", "", "No game sync"),
        (None, "surface", "stone", "no value named"),
        (None, "speed", "fast", "no value named"),
        (Some(SyncKind::Trigger), "speed", "", "No game sync"),
    ] {
        let refused = resolve(&entries, kind, name, value).unwrap_err();
        assert!(refused.contains(reason), "{refused}");
    }
}

#[test]
fn a_rename_that_would_merge_or_miss_is_refused() {
    let documents = listed_project();
    let entries = index(&documents);
    let refuse = |target: &SyncTarget, name: &str, reason: &str| {
        let refused = check_rename(&documents, &entries, target, name).unwrap_err();
        assert!(refused.contains(reason), "{name}: {refused}");
    };
    let speed = parameter("speed");
    refuse(&speed, "", "cannot be empty");
    refuse(&speed, "speed", "already named");
    refuse(&speed, "Distance", "built-in");
    refuse(&speed, "surface", "already names a parameter");
    refuse(&parameter("Distance"), "pace", "built-in");
    refuse(&SyncTarget::Trigger("hit".to_string()), "hit", "already named");
    refuse(
        &SyncTarget::Label {
            parameter: "surface".to_string(),
            label: "grass".to_string(),
        },
        "wood",
        "already has a value",
    );
    refuse(
        &SyncTarget::Label {
            parameter: "surface".to_string(),
            label: "grass".to_string(),
        },
        DIALOGUE_WILDCARD,
        "wildcard",
    );
    refuse(
        &SyncTarget::State {
            group: "combat".to_string(),
            state: "calm".to_string(),
        },
        "alert",
        "already has a value",
    );

    // Each namespace is its own, so a trigger may share a parameter's name.
    let allowed = [
        (speed, "pace"),
        (SyncTarget::Trigger("hit".to_string()), "speed"),
        (SyncTarget::StateGroup("combat".to_string()), "speed"),
        (
            SyncTarget::State {
                group: "combat".to_string(),
                state: "calm".to_string(),
            },
            "wood",
        ),
    ];
    for (target, name) in &allowed {
        check_rename(&documents, &entries, target, name).unwrap();
    }

    let mut other = listed_project();
    other.state_groups.push((
        "assets/stealth.acaciadata".to_string(),
        toml::from_str(&GROUP.replace("combat", "stealth")).unwrap(),
    ));
    let entries = index(&other);
    let refused = check_rename(
        &other,
        &entries,
        &SyncTarget::StateGroup("combat".to_string()),
        "stealth",
    )
    .unwrap_err();
    assert!(refused.contains("already names a state group"), "{refused}");

    let mut unread = listed_project();
    unread.unreadable.push("assets/broken.acaciadata: bad".to_string());
    let entries = index(&unread);
    let refused = check_rename(&unread, &entries, &parameter("speed"), "pace").unwrap_err();
    assert!(refused.contains("assets/broken.acaciadata"), "{refused}");
    let refused = check_scope(&unread, &parameter("speed"), "owner").unwrap_err();
    assert!(refused.contains("assets/broken.acaciadata"), "{refused}");
}

#[test]
fn scope_is_set_on_every_declaration_and_keeps_other_flags() {
    let mut event = event_with(vec![
        continuous(
            "speed",
            1.0,
            AudioEventParameterFlags::GLOBAL | AudioEventParameterFlags::READ_ONLY,
        ),
        continuous("other", 1.0, AudioEventParameterFlags::GLOBAL),
    ]);
    set_scope(&mut event, "speed", AudioEventParameterFlags::OWNER);
    assert_eq!(
        event.parameters[0].flags,
        AudioEventParameterFlags::OWNER | AudioEventParameterFlags::READ_ONLY
    );
    assert_eq!(event.parameters[1].flags, AudioEventParameterFlags::GLOBAL);
    set_scope(&mut event, "speed", AudioEventParameterFlags::empty());
    assert_eq!(event.parameters[0].flags, AudioEventParameterFlags::READ_ONLY);
    event.validate().unwrap();
}

#[test]
fn a_scope_the_engine_would_refuse_is_refused() {
    let documents = project(vec![
        (
            "a.acaciadata",
            event_with(vec![
                continuous("same", 1.0, AudioEventParameterFlags::empty()),
                continuous("apart", 1.0, AudioEventParameterFlags::empty()),
            ]),
        ),
        (
            "b.acaciadata",
            event_with(vec![
                continuous("same", 1.0, AudioEventParameterFlags::GLOBAL),
                continuous("apart", 2.0, AudioEventParameterFlags::empty()),
            ]),
        ),
    ]);
    assert_eq!(
        check_scope(&documents, &parameter("same"), "owner"),
        Ok(AudioEventParameterFlags::OWNER)
    );
    assert_eq!(
        check_scope(&documents, &parameter("same"), "global"),
        Ok(AudioEventParameterFlags::GLOBAL)
    );
    for scope in ["global", "owner"] {
        let refused = check_scope(&documents, &parameter("apart"), scope).unwrap_err();
        assert!(
            refused.contains("a.acaciadata and b.acaciadata declare 'apart' differently"),
            "{refused}"
        );
    }
    assert_eq!(
        check_scope(&documents, &parameter("apart"), "instance"),
        Ok(AudioEventParameterFlags::empty())
    );

    for (target, scope, reason) in [
        (parameter("same"), "shared", "is not a scope"),
        (parameter("Distance"), "global", "built-in"),
        (parameter("nowhere"), "global", "No event declares"),
        (
            SyncTarget::Trigger("hit".to_string()),
            "global",
            "Only a switch or an RTPC",
        ),
    ] {
        let refused = check_scope(&documents, &target, scope).unwrap_err();
        assert!(refused.contains(reason), "{refused}");
    }
}

#[test]
fn what_is_wrong_across_the_project_is_reported() {
    assert!(project_problems(&listed_project()).is_empty());

    let mut documents = project(vec![
        (
            "a.acaciadata",
            event_with(vec![
                continuous("shared", 1.0, AudioEventParameterFlags::GLOBAL),
                continuous("mixed", 1.0, AudioEventParameterFlags::empty()),
                continuous("apart", 1.0, AudioEventParameterFlags::empty()),
            ]),
        ),
        (
            "b.acaciadata",
            event_with(vec![
                continuous("shared", 2.0, AudioEventParameterFlags::GLOBAL),
                continuous("mixed", 1.0, AudioEventParameterFlags::GLOBAL),
                continuous("apart", 2.0, AudioEventParameterFlags::empty()),
            ]),
        ),
    ]);
    documents.state_groups = vec![
        ("c.acaciadata".to_string(), group()),
        ("d.acaciadata".to_string(), group()),
    ];
    documents.unreadable.push("e.acaciadata: bad".to_string());
    let problems = project_problems(&documents);
    let holds = |part: &str| problems.iter().any(|line| line.contains(part));
    assert!(
        holds("a.acaciadata and b.acaciadata declare 'shared' differently"),
        "{problems:?}"
    );
    assert!(holds("conflicting global parameter definitions"), "{problems:?}");
    assert!(
        holds("'mixed' has more than one scope: instance in a.acaciadata, global in b.acaciadata."),
        "{problems:?}"
    );
    assert!(
        holds("c.acaciadata and d.acaciadata both define state group 'combat'"),
        "{problems:?}"
    );
    assert!(holds("e.acaciadata: bad"), "{problems:?}");
    // Each instance holds its own, so instance parameters may differ.
    assert!(!holds("'apart'"), "{problems:?}");
}

#[test]
fn what_the_mixer_binds_is_a_global_parameter_of_the_project() {
    let mut documents = project(vec![(
        "assets/runner.acaciadata",
        event_with(vec![continuous("speed", 1.0, AudioEventParameterFlags::GLOBAL)]),
    )]);
    let bound = continuous("speed", 1.0, AudioEventParameterFlags::GLOBAL);
    documents.mixer.bus_bindings.parameters.push(bound);
    let entries = index(&documents);
    let speed = entries.iter().find(|entry| entry.name == "speed").unwrap();
    assert_eq!(speed.scope, "global");
    assert!(
        speed
            .uses
            .iter()
            .any(|used| { used.path == MIXER_SETTINGS_PATH && used.site == "bus_bindings.parameters[0].name" })
    );
    assert_eq!(project_problems(&documents), Vec::<String>::new());

    let refused = check_scope(&documents, &parameter("speed"), "instance").unwrap_err();
    assert!(refused.contains("stays global"), "{refused}");
    assert!(check_scope(&documents, &parameter("speed"), "owner").is_err());
    assert!(check_scope(&documents, &parameter("speed"), "global").is_ok());

    // The engine shares the row only when both say the same.
    documents.mixer.bus_bindings.parameters[0] = continuous("speed", 2.0, AudioEventParameterFlags::GLOBAL);
    let problems = project_problems(&documents);
    assert!(
        problems
            .iter()
            .any(|line| line.contains("declare 'speed' differently") && line.contains(MIXER_SETTINGS_PATH)),
        "{problems:?}"
    );

    // A parameter only the mixer declares has a scope, and its name is taken.
    documents.events.clear();
    let entries = index(&documents);
    let speed = entries.iter().find(|entry| entry.name == "speed").unwrap();
    assert_eq!(speed.scope, "global");
    assert!(check_rename(&documents, &entries, &parameter("rain"), "speed").is_err());
}
