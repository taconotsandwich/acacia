use super::*;

fn entry(path: &[&str], event: &str) -> DialogueEntry {
    DialogueEntry {
        path: path.iter().map(|label| (*label).to_owned()).collect(),
        event: event.into(),
        weight: 1.0,
    }
}

fn dialogue(arguments: &[&str], entries: Vec<DialogueEntry>) -> DialogueEvent {
    DialogueEvent {
        arguments: arguments.iter().map(|argument| (*argument).to_owned()).collect(),
        entries,
        fallback: None,
        child: ChildOptions::default(),
    }
}

#[test]
fn arguments_must_be_nonempty_and_unique() {
    dialogue(&["who", "mood"], vec![entry(&["*", "*"], "line")])
        .validate()
        .expect("two distinct arguments");
    for arguments in [&["", "mood"][..], &["who", "who"]] {
        let error = dialogue(arguments, vec![entry(&["*", "*"], "line")])
            .validate()
            .unwrap_err();
        assert!(error.to_string().contains("must be nonempty and unique"), "{error}");
    }
}

#[test]
fn the_most_specific_matching_path_wins() {
    let event = dialogue(
        &["who", "mood"],
        vec![
            entry(&["*", "*"], "anyone"),
            entry(&["*", "angry"], "anyone angry"),
            entry(&["hero", "*"], "hero"),
            entry(&["hero", "calm"], "calm hero"),
            entry(&["villain", "*"], "villain"),
        ],
    );
    let best = |who: &'static str, mood: &'static str| {
        event
            .best_path(|argument| match argument {
                "who" => Some(who),
                "mood" => Some(mood),
                _ => None,
            })
            .map(<[String]>::to_vec)
    };
    let path = |labels: &[&str]| Some(labels.iter().map(|label| (*label).to_owned()).collect::<Vec<_>>());
    assert_eq!(best("hero", "calm"), path(&["hero", "calm"]));
    // One exact label each: the exact label at the earlier argument wins.
    assert_eq!(best("hero", "angry"), path(&["hero", "*"]));
    assert_eq!(best("villain", "calm"), path(&["villain", "*"]));
    assert_eq!(best("sidekick", "angry"), path(&["*", "angry"]));
    assert_eq!(best("sidekick", "calm"), path(&["*", "*"]));
}

#[test]
fn no_path_matches_without_a_wildcard_or_the_label() {
    let event = dialogue(&["who"], vec![entry(&["hero"], "hero")]);
    assert_eq!(event.best_path(|_| Some("villain")), None);
    assert_eq!(event.best_path(|_| None), None);
}
