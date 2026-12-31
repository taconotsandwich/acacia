use super::*;

fn case(label: &str, event: &str) -> SwitchCase {
    SwitchCase {
        label: label.into(),
        event: event.into(),
    }
}

fn switch(cases: Vec<SwitchCase>) -> SwitchContainer {
    SwitchContainer {
        parameter: "surface".into(),
        cases,
        default_event: None,
        crossfade: AudioFade::IMMEDIATE,
        child: ChildOptions::default(),
    }
}

#[test]
fn case_labels_must_be_unique_but_events_may_repeat() {
    switch(vec![case("grass", "soft"), case("stone", "hard"), case("wood", "hard")])
        .validate()
        .expect("distinct labels");
    let error = switch(vec![
        case("grass", "soft"),
        case("stone", "hard"),
        case("grass", "hard"),
    ])
    .validate()
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cases[2].label: must be nonempty and unique"),
        "{error}"
    );
}
