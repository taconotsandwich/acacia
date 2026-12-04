use super::*;

fn case(label: &str, event: &str) -> SwitchCase {
    SwitchCase {
        label: label.into(),
        event: event.into(),
    }
}

fn music(default_event: Option<&str>) -> MusicSwitchContainer {
    MusicSwitchContainer {
        parameter: "intensity".into(),
        cases: vec![
            case("calm", "explore"),
            case("tense", "combat"),
            case("alert", "explore"),
        ],
        default_event: default_event.map(str::to_owned),
        rules: Vec::new(),
        stingers: StingerTable::default(),
        child: ChildOptions::default(),
    }
}

#[test]
fn cases_playing_one_event_share_its_slot() {
    let music = music(Some("ambient"));
    assert_eq!(music.slot(Some(0)), Some(0));
    assert_eq!(music.slot(Some(1)), Some(1));
    assert_eq!(music.slot(Some(2)), Some(0));
    assert_eq!(music.event_at(0), Some("explore"));
    assert_eq!(music.event_at(1), Some("combat"));
}

#[test]
fn content_no_case_names_plays_the_default_past_the_cases() {
    let with_default = music(Some("ambient"));
    assert_eq!(with_default.slot(None), Some(3));
    assert_eq!(with_default.event_at(3), Some("ambient"));
    assert_eq!(music(None).slot(None), None);

    let shared = music(Some("combat"));
    assert_eq!(shared.slot(None), Some(1), "a default some case plays shares its slot");
}
