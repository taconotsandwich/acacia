use super::*;

const fn conditions(latency_ms: u32, jitter_ms: u32, loss_percent: f32) -> NetLinkConditionsSnapshot {
    NetLinkConditionsSnapshot {
        latency_ms,
        jitter_ms,
        loss_percent,
    }
}

const fn set(latency_ms: Option<u32>, jitter_ms: Option<u32>, loss_percent: Option<f32>) -> NetInspectionCommand {
    NetInspectionCommand::SetLinkConditions {
        latency_ms,
        jitter_ms,
        loss_percent,
    }
}

fn form(latency: &str, jitter: &str, loss: &str) -> LinkForm {
    let mut form = LinkForm::default();
    for (field, text) in LinkField::ALL.into_iter().zip([latency, jitter, loss]) {
        form.set_text(field, text.to_owned());
    }
    form
}

fn refusals(form: &LinkForm) -> [Option<&str>; 3] {
    LinkField::ALL.map(|field| form.refusal(field))
}

#[test]
fn the_common_links_say_their_numbers() {
    let links: Vec<_> = COMMON_LINKS
        .iter()
        .map(|link| (link.name, describe(&link.conditions)))
        .collect();

    assert_eq!(
        links,
        [
            ("Off", "not simulated".to_owned()),
            ("LAN", "1 ms ± 0 ms, 0 % loss".to_owned()),
            ("Good Wi-Fi", "10 ms ± 5 ms, 0.5 % loss".to_owned()),
            ("Mobile", "50 ms ± 20 ms, 2 % loss".to_owned()),
            ("Bad", "150 ms ± 50 ms, 10 % loss".to_owned()),
        ]
    );
}

#[test]
fn a_link_with_one_condition_is_simulated() {
    for (link, text) in [
        (conditions(1, 0, 0.0), "1 ms ± 0 ms, 0 % loss"),
        (conditions(0, 1, 0.0), "0 ms ± 1 ms, 0 % loss"),
        (conditions(0, 0, 0.1), "0 ms ± 0 ms, 0.1 % loss"),
    ] {
        assert_eq!(describe(&link), text);
    }
}

#[test]
fn the_fields_stand_for_a_command_and_an_empty_one_keeps_its_condition() {
    for (mut form, command) in [
        (LinkForm::default(), set(None, None, None)),
        (form("40", "", " "), set(Some(40), None, None)),
        (form("", " 7 ", ""), set(None, Some(7), None)),
        (form("", "", "2.5"), set(None, None, Some(2.5))),
        (form("10001", "0", "100"), set(Some(10_001), Some(0), Some(100.0))),
    ] {
        assert_eq!(form.command(), Some(command));
        assert_eq!(refusals(&form), [None; 3]);
    }
}

#[test]
fn a_field_without_a_number_says_which_values_there_are() {
    let mut form = form("fast", " -1 ", "ten");

    assert_eq!(form.command(), None);

    assert_eq!(
        refusals(&form),
        [
            Some("`fast` is not a whole number of milliseconds from 0 to 10000"),
            Some("`-1` is not a whole number of milliseconds from 0 to 10000"),
            Some("`ten` is not a percentage from 0 to below 100"),
        ]
    );

    form.fill(&conditions(1, 2, 0.5));
    assert_eq!(form.command(), Some(set(Some(1), Some(2), Some(0.5))));
    assert_eq!(refusals(&form), [None; 3]);
}

#[test]
fn a_link_fills_the_fields_with_its_numbers() {
    let mut form = form("1", "2", "3");

    form.fill(&conditions(50, 20, 2.5));

    assert_eq!(LinkField::ALL.map(|field| form.text(field)), ["50", "20", "2.5"]);
}

#[test]
fn a_refusal_stands_beside_the_field_whose_launch_key_it_names() {
    for (index, field) in LinkField::ALL.into_iter().enumerate() {
        let mut form = LinkForm::default();
        let about_value = format!("`{}` needs {}", field.key(), field.form());

        assert_eq!(form.refuse(&format!("the game says: {about_value}")), about_value);

        let mut expected = [None; 3];
        expected[index] = Some(about_value.as_str());
        assert_eq!(refusals(&form), expected);
        form.clear_refusals();
        assert_eq!(refusals(&form), [None; 3]);
    }
}

#[test]
fn a_reason_that_names_no_launch_key_stands_beside_no_field() {
    let mut form = LinkForm::default();

    assert_eq!(form.refuse("the session does not run"), "the session does not run");
    assert_eq!(refusals(&form), [None; 3]);
}
