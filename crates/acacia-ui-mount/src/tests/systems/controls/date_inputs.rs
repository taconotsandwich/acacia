//! What the date-like inputs hold (HTML §4.10.5.1.7 to §4.10.5.1.11), the
//! segments their faces show and edit, the picker they pick in, and their
//! value as a number.

use acacia_ui_api::{UIActionModifiers, UICommandError, UIPopupReason};

use crate::ecs_dom::UIWorldViews;
use crate::systems::controls::calendar::{self, CalendarClick, CalendarMove};
use crate::systems::controls::date_field::{self, Segment};
use crate::systems::controls::date_time::{self, DateKind, DateRange};
use crate::systems::controls::{ControlKind, control_kind, picker};
use crate::test_support::systems::{canvas, input_canvas, node_index, settle_documents, with_canvas_mut};

const DAY: f64 = 86_400_000.0;

const PAGE: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 600px; height: 600px; }
</style></head><body>
<input type="date" id="date" value="2024-05-17" min="2024-05-10">
<input type="date" id="bad" value="2024-02-30">
<input type="Month" id="month" value="2024-05" max="2024-08">
<input type="week" id="week" value="2020-W53">
<input type="time" id="time" value="09:30" step="900">
<input type="time" id="seconds" value="09:30" step="1">
<input type="datetime-local" id="local" value="2024-05-17 10:30:00.000">
<input type="number" id="number" value="2.5">
<input type="range" id="range" value="20">
<input type="text" id="text" value="words">
</body></html>"##;

#[test]
fn each_kind_keeps_a_valid_string_and_empties_any_other() {
    use DateKind::{Date, DateTimeLocal, Month, Time, Week};
    for (kind, text, held) in [
        (Date, "2024-02-29", "2024-02-29"),
        (Date, "2023-02-29", ""),
        (Date, "2024-5-17", ""),
        (Date, "0000-01-01", ""),
        (Date, "275760-09-13", "275760-09-13"),
        (Date, "275761-01-01", ""),
        (Date, "2024-05-17 ", ""),
        (Month, "2024-12", "2024-12"),
        (Month, "2024-13", ""),
        (Week, "2020-W53", "2020-W53"),
        (Week, "2021-W53", ""),
        (Week, "2021-w01", ""),
        (Time, "23:59:59.999", "23:59:59.999"),
        (Time, "09:30:00.5", "09:30:00.5"),
        (Time, "09:30:00.0001", ""),
        (Time, "24:00", ""),
        (Time, "9:30", ""),
        (DateTimeLocal, "2024-05-17T10:30", "2024-05-17T10:30"),
        (DateTimeLocal, "2024-05-17 10:30:00.000", "2024-05-17T10:30"),
        (DateTimeLocal, "2024-05-17T10:30:05.250", "2024-05-17T10:30:05.25"),
        (DateTimeLocal, "2024-05-17t10:30", ""),
    ] {
        assert_eq!(kind.sanitize(text), held, "{kind:?} {text:?}");
    }
    assert_eq!(DateKind::of_type("DateTime-Local"), Some(DateTimeLocal));
    assert_eq!(
        DateKind::of_type("datetime"),
        None,
        "the retired `datetime` type is text"
    );
}

#[test]
fn each_kind_reads_its_value_as_the_number_html_says() {
    use DateKind::{Date, DateTimeLocal, Month, Time, Week};
    assert_eq!(Date.parse("1970-01-02"), Some(DAY));
    assert_eq!(Date.parse("1969-12-31"), Some(-DAY));
    assert_eq!(Month.parse("1970-02"), Some(1.0));
    assert_eq!(Month.parse("1969-12"), Some(-1.0));
    assert_eq!(
        Week.parse("1970-W01"),
        Some(-3.0 * DAY),
        "a week is its Monday, 1969-12-29"
    );
    assert_eq!(Time.parse("01:02:03.4"), Some(3_723_400.0));
    assert_eq!(DateTimeLocal.parse("1970-01-02T00:00:01"), Some(DAY + 1000.0));

    assert_eq!(Date.format(-1.0).as_deref(), Some("1969-12-31"));
    assert_eq!(Date.format(DAY * 19_860.5).as_deref(), Some("2024-05-17"));
    assert_eq!(Month.format(653.0).as_deref(), Some("2024-06"));
    assert_eq!(Week.format(0.0).as_deref(), Some("1970-W01"));
    assert_eq!(Week.format(DAY * 18_627.0).as_deref(), Some("2020-W53"));
    assert_eq!(
        Time.format(-1.0).as_deref(),
        Some("23:59:59.999"),
        "a time wraps the day"
    );
    assert_eq!(Time.format(DAY + 60_000.0).as_deref(), Some("00:01"));
    assert_eq!(DateTimeLocal.format(1500.0).as_deref(), Some("1970-01-01T00:00:01.5"));
    assert_eq!(Date.format(f64::NAN), None);
    assert_eq!(Date.format(-62_135_596_800_001.0), None, "before year 1");
    for (kind, text) in [
        (Date, "2024-05-17"),
        (Month, "0001-01"),
        (Week, "2024-W01"),
        (Time, "12:34:56.789"),
        (DateTimeLocal, "2024-02-29T23:59"),
    ] {
        let number = kind.parse(text).unwrap();
        assert_eq!(kind.format(number).as_deref(), Some(text), "{kind:?}");
    }
    assert_eq!(date_time::weeks_in_year(2015), 53, "2015 began on a Thursday");
    assert_eq!(date_time::weeks_in_year(2016), 52);
    assert_eq!(
        date_time::weeks_in_year(2020),
        53,
        "2020 was a leap year begun on a Wednesday"
    );
}

#[test]
fn min_max_and_step_decide_what_an_input_allows() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 600);
    let [date, month, week, time] = ["#date", "#month", "#week", "#time"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);

            let dates = DateRange::of(view, date, DateKind::Date);
            assert_eq!(dates.step, Some(DAY));
            assert!(!dates.allows(DateKind::Date.parse("2024-05-09").unwrap()));
            assert!(dates.allows(DateKind::Date.parse("2024-05-10").unwrap()));

            let months = DateRange::of(view, month, DateKind::Month);
            assert!(months.allows(DateKind::Month.parse("2024-08").unwrap()));
            assert!(!months.allows(DateKind::Month.parse("2024-09").unwrap()));

            let weeks = DateRange::of(view, week, DateKind::Week);
            assert_eq!(weeks.step, Some(7.0 * DAY));
            assert_eq!(
                weeks.base,
                DateKind::Week.parse("2020-W53").unwrap(),
                "steps count from the written value"
            );

            let times = DateRange::of(view, time, DateKind::Time);
            assert_eq!(times.step, Some(900_000.0));
            assert!(times.allows(DateKind::Time.parse("09:45").unwrap()));
            assert!(!times.allows(DateKind::Time.parse("09:40").unwrap()));
        }

        state.set_value_slot(world, time, "min", "22:00");
        state.set_value_slot(world, time, "max", "02:00");
        state.set_value_slot(world, time, "step", "Any");
        let wrapped = DateRange::of(UIWorldViews::new(world).tree(state), time, DateKind::Time);
        assert_eq!(wrapped.step, None);
        assert!(wrapped.allows(DateKind::Time.parse("23:17").unwrap()));
        assert!(wrapped.allows(DateKind::Time.parse("01:00").unwrap()));
        assert!(
            !wrapped.allows(DateKind::Time.parse("12:00").unwrap()),
            "a time's max before its min wraps past midnight"
        );
    });
}

#[test]
fn a_date_like_input_shows_its_value_in_segments() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 600);
    let [date, bad, week, seconds, local] =
        ["#date", "#bad", "#week", "#seconds", "#local"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(control_kind(view, date), Some(ControlKind::DateTime));
            assert_eq!(picker::value(view, bad), "", "a date that does not exist is no value");
            assert_eq!(view.text(bad), Some("yyyy-mm-dd"));
            assert_eq!(view.text(date), Some("2024-05-17"));
            assert_eq!(view.text(week), Some("2020-W53"));
            assert_eq!(view.text(seconds), Some("09:30:00"), "a step of a second shows seconds");
            assert_eq!(picker::value(view, local), "2024-05-17T10:30");
            assert_eq!(view.text(local), Some("2024-05-17 10:30"));
            assert_eq!(date_field::active_range(view, date), Some(0..4));
        }

        assert!(picker::set_value(world, state, bad, "2024-01-31"));
        assert_eq!(UIWorldViews::new(world).tree(state).text(bad), Some("2024-01-31"));
        assert!(picker::set_value(world, state, bad, "not a date"));
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        assert_eq!(picker::value(view, bad), "");
        assert_eq!(view.text(bad), Some("yyyy-mm-dd"));
    });
}

#[test]
fn the_keyboard_edits_one_segment_at_a_time() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 600);
    let [bad, date, time] = ["#bad", "#date", "#time"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        for digit in [2, 0, 2, 4, 3] {
            assert!(!date_field::edit(world, state, bad, |field| field.type_digit(digit)));
        }
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(view.text(bad), Some("2024-03-dd"), "a 3 cannot start a two-digit month");
            assert_eq!(date_field::field(view, bad).unwrap().active(), 2);
        }
        assert!(
            date_field::edit(world, state, bad, |field| field.type_digit(1)),
            "the 1st of March is a date"
        );
        assert!(date_field::edit(world, state, bad, |field| field.type_digit(5)));
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(picker::value(view, bad), "2024-03-15");
            assert_eq!(view.text(bad), Some("2024-03-15"));
        }

        assert!(date_field::edit(world, state, bad, |field| field.step(1, None)));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), bad), "2024-03-16");
        assert!(date_field::edit(world, state, bad, |field| {
            field.move_active(-1);
            field.step(-3, None);
        }));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), bad),
            "2024-12-16",
            "a month wraps around the year"
        );
        assert!(date_field::edit(world, state, bad, |field| field.clear()));
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(picker::value(view, bad), "");
            assert_eq!(
                view.text(bad),
                Some("2024-mm-16"),
                "the other segments keep what they hold"
            );
            assert_eq!(date_field::active_range(view, bad), Some(5..7));
        }
        assert!(date_field::edit(world, state, bad, |field| field.step(-1, None)));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), bad),
            "2024-12-16",
            "an empty segment stepped down starts at its end"
        );

        assert!(date_field::edit(world, state, date, |field| {
            field.move_active(1);
            field.type_digit(0);
            field.type_digit(2);
            field.type_digit(3);
            field.type_digit(0);
        }));
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        assert_eq!(picker::value(view, date), "", "February has no 30th");
        assert_eq!(view.text(date), Some("2024-02-30"));
        let segments: Vec<Segment> = date_field::field(view, time)
            .unwrap()
            .segments()
            .iter()
            .map(|(segment, _)| *segment)
            .collect();
        assert_eq!(segments, [Segment::Hour, Segment::Minute]);
    });
}

#[test]
fn the_calendar_shows_the_month_of_the_value_and_what_the_input_allows() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 600);
    let date = node_index(&world, canvas, "#date");
    let modifiers = UIActionModifiers::default();
    assert!(with_canvas_mut(&mut world, canvas, |world, state| {
        picker::open(world, state, None, canvas, date, modifiers)
    }));
    settle_documents(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let nodes = state
            .input_picker
            .as_ref()
            .unwrap()
            .section(picker::PickerSection::Calendar)
            .to_vec();
        let ninth = nodes[14 + 8 + 4];
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert!(!view.is_hidden(nodes[0]));
            assert_eq!(view.text(nodes[3]), Some("May 2024"));
            assert_eq!(view.text(nodes[7]), Some("Mo"));
            // May 2024 begins on a Wednesday, so its first row starts on Monday
            // April 29, and the 17th is the Friday of the third row.
            let first_row = &nodes[14..22];
            assert_eq!(view.text(first_row[1]), Some("29"));
            assert!(view.value(first_row[1], "data-outside").is_some());
            assert_eq!(view.text(first_row[0]), Some("18"), "the ISO week number");
            let seventeenth = nodes[14 + 2 * 8 + 5];
            assert_eq!(view.text(seventeenth), Some("17"));
            assert_eq!(view.value(seventeenth, "aria-selected"), Some("true"));
            assert_eq!(view.text(ninth), Some("9"));
            assert_eq!(view.value(ninth, "aria-disabled"), Some("true"), "before min");
            let fill = view.style(seventeenth).background_color;
            assert!(
                fill.a == 1.0 && (fill.b - 237.0 / 255.0).abs() < 1e-4,
                "the user-agent picker sheet reads what a cell says, got {fill:?}"
            );
            assert_eq!(view.style(nodes[14 + 2 * 8 + 4]).background_color.a, 0.0);
        }

        assert_eq!(
            calendar::click(world, state, ninth),
            CalendarClick::Nothing,
            "a disabled day cannot be picked"
        );
        let twentieth = nodes[14 + 3 * 8 + 1];
        assert_eq!(
            calendar::click(world, state, twentieth),
            CalendarClick::Picked {
                changed: true,
                close: true
            }
        );
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), date), "2024-05-20");
        assert_eq!(
            calendar::click(world, state, nodes[4]),
            CalendarClick::Shown,
            "the next button shows June"
        );
        assert_eq!(UIWorldViews::new(world).tree(state).text(nodes[3]), Some("June 2024"));

        assert!(!calendar::move_active(world, state, CalendarMove::Rows(1)));
        assert!(!calendar::move_active(world, state, CalendarMove::Cells(-1)));
        assert_eq!(calendar::choose_active(world, state), Some(true));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), date),
            "2024-06-26",
            "June 20, a week on and a day back"
        );
        assert!(!calendar::move_active(world, state, CalendarMove::Pages(-2)));
        assert_eq!(UIWorldViews::new(world).tree(state).text(nodes[3]), Some("April 2024"));
        assert_eq!(
            calendar::choose_active(world, state),
            None,
            "April 26 is before min, so nothing is picked"
        );
        assert!(picker::close(
            world,
            state,
            None,
            canvas,
            UIPopupReason::Escape,
            modifiers
        ));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), date),
            "2024-06-26",
            "a date-like input committed each pick as it was made"
        );
    });
}

#[test]
fn the_month_week_and_time_pickers_pick_their_parts() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 600);
    let [month, week, time, local] = ["#month", "#week", "#time", "#local"].map(|id| node_index(&world, canvas, id));
    let modifiers = UIActionModifiers::default();
    with_canvas_mut(&mut world, canvas, |world, state| {
        assert!(picker::open(world, state, None, canvas, month, modifiers));
        let months = {
            let picker_state = state.input_picker.as_ref().unwrap();
            assert!(picker_state.section(picker::PickerSection::Calendar).is_empty());
            picker_state.section(picker::PickerSection::Months).to_vec()
        };
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(view.text(months[3]), Some("2024"));
            assert_eq!(view.text(months[6 + 4]), Some("May"));
            assert_eq!(view.value(months[6 + 4], "aria-selected"), Some("true"));
            assert_eq!(
                view.value(months[6 + 8], "aria-disabled"),
                Some("true"),
                "September is past max"
            );
        }
        assert_eq!(
            calendar::click(world, state, months[6 + 1]),
            CalendarClick::Picked {
                changed: true,
                close: true
            }
        );
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), month), "2024-02");

        assert!(picker::open(world, state, None, canvas, week, modifiers));
        let calendar_nodes = state
            .input_picker
            .as_ref()
            .unwrap()
            .section(picker::PickerSection::Calendar)
            .to_vec();
        // December 2020 begins on a Tuesday, so its last row runs from Monday
        // January 4 to Sunday January 10.
        let january_7 = calendar_nodes[14 + 5 * 8 + 4];
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert!(view.value(calendar_nodes[5], "data-weeks").is_some());
            assert!(view.is_hidden(months[0]), "a week does not pick with the month grid");
            assert_eq!(view.text(january_7), Some("7"));
        }
        assert_eq!(
            calendar::click(world, state, january_7),
            CalendarClick::Picked {
                changed: true,
                close: true
            }
        );
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), week),
            "2021-W01",
            "a day picks the week it is in"
        );

        assert!(picker::open(world, state, None, canvas, time, modifiers));
        let clock = state
            .input_picker
            .as_ref()
            .unwrap()
            .section(picker::PickerSection::Clock)
            .to_vec();
        let (hours, minutes, seconds) = (1, 26, 87);
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert!(view.is_hidden(clock[seconds]), "no seconds at a step of 15 minutes");
            assert_eq!(view.value(clock[hours + 1 + 9], "aria-selected"), Some("true"));
            assert_eq!(view.value(clock[minutes + 1 + 30], "aria-selected"), Some("true"));
            assert_eq!(
                view.value(clock[minutes + 1 + 40], "aria-disabled"),
                Some("true"),
                "off the step"
            );
        }
        assert_eq!(
            calendar::click(world, state, clock[hours + 1 + 14]),
            CalendarClick::Picked {
                changed: true,
                close: false
            }
        );
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), time), "14:30");
        assert!(!calendar::move_active(world, state, CalendarMove::Unit(1)));
        assert!(calendar::move_active(world, state, CalendarMove::Time(-2)));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), time),
            "14:28",
            "the arrows step the active column"
        );

        assert!(picker::open(world, state, None, canvas, local, modifiers));
        let day = {
            let picker_state = state.input_picker.as_ref().unwrap();
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert!(!view.is_hidden(picker_state.section(picker::PickerSection::Calendar)[0]));
            assert!(!view.is_hidden(picker_state.section(picker::PickerSection::Clock)[0]));
            picker_state.section(picker::PickerSection::Calendar)[14 + 8 + 1]
        };
        assert_eq!(
            calendar::click(world, state, day),
            CalendarClick::Picked {
                changed: true,
                close: false
            }
        );
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), local),
            "2024-05-06T10:30",
            "a day keeps the time already held"
        );
    });
}

#[test]
fn value_as_number_reads_and_writes_the_number_an_input_holds() {
    use crate::presentation::{element_of, presentation_value_as_number, set_presentation_value_as_number};

    let (mut world, canvas) = input_canvas(PAGE, 600, 600);
    let [date, bad, number, range, text] =
        ["#date", "#bad", "#number", "#range", "#text"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        let [date, bad, number, range, text] = [date, bad, number, range, text].map(|node| state.identify(node));

        assert_eq!(
            presentation_value_as_number(world, state, date),
            Ok(Some(DAY * 19_860.0))
        );
        assert_eq!(
            presentation_value_as_number(world, state, bad),
            Ok(None),
            "no date is no number"
        );
        assert_eq!(presentation_value_as_number(world, state, number), Ok(Some(2.5)));
        assert_eq!(presentation_value_as_number(world, state, range), Ok(Some(20.0)));
        assert_eq!(
            presentation_value_as_number(world, state, text),
            Err(UICommandError::WrongValueKind)
        );

        let node = element_of(world, state, date).unwrap();
        assert_eq!(
            set_presentation_value_as_number(world, state, date, Some(DAY * 19_861.25)),
            Ok(true)
        );
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), node),
            "2024-05-18",
            "the day the number falls in"
        );
        assert_eq!(set_presentation_value_as_number(world, state, date, None), Ok(true));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), node), "");
        assert_eq!(
            set_presentation_value_as_number(world, state, date, Some(f64::INFINITY)),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(
            set_presentation_value_as_number(world, state, date, Some(f64::NAN)),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(
            set_presentation_value_as_number(world, state, number, Some(7.0)),
            Ok(true)
        );
        assert_eq!(presentation_value_as_number(world, state, number), Ok(Some(7.0)));
        assert_eq!(set_presentation_value_as_number(world, state, number, None), Ok(true));
        assert_eq!(presentation_value_as_number(world, state, number), Ok(None));
        assert_eq!(set_presentation_value_as_number(world, state, range, None), Ok(true));
        assert_eq!(
            presentation_value_as_number(world, state, range),
            Ok(Some(50.0)),
            "an emptied range holds its default"
        );
        assert_eq!(
            set_presentation_value_as_number(world, state, text, Some(1.0)),
            Err(UICommandError::PropertyNotWritable)
        );
    });
}

#[test]
fn a_focused_face_fills_its_focused_segment_and_every_face_draws_its_calendar_icon() {
    let page = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 300px; height: 100px; }
#plain::picker-icon { color: #ff0000; }
#bare::picker-icon { content: none; }
</style></head><body>
<input type="date" id="plain" value="2024-05-17"><input type="date" id="bare">
</body></html>"#;
    let (mut world, canvas_entity) = input_canvas(page, 300, 100);
    let [plain, bare] = ["#plain", "#bare"].map(|id| node_index(&world, canvas_entity, id));
    settle_documents(&mut world);
    let state = canvas(&world, canvas_entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let layout = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 20.0,
    };
    let paint = |input: acacia_core::Entity, focused: bool| {
        let mut geo = crate::geometry_cache::NodeGeometry::default();
        let paint_state = crate::systems::controls::TextInputPaintState {
            shaped: None,
            display_shaped: view.shaped_text(input),
            text: "",
            focused,
            caret: 0,
            caret_shown: false,
            selection: 0..0,
            composition_range: None,
            clip: None,
        };
        crate::systems::controls::append_control_parts(&mut geo, view, input, &layout, &layout, paint_state, 1.0);
        geo.control_rects
    };
    assert!(view.shaped_text(plain).is_some(), "the face is the input's own run");
    let icon = paint(plain, false);
    assert_eq!(icon.len(), 7, "a calendar's outline, bar and rings");
    assert!(
        icon.iter().all(|rect| rect.color[0] > 0.99 && rect.color[1] < 0.01),
        "in the ::picker-icon colour"
    );
    let focused = paint(plain, true);
    assert_eq!(focused.len(), 8, "the focused segment's fill, then the icon");
    assert!(
        focused[0].size[0] > 0.0 && focused[0].size[0] < 60.0,
        "the year, not the whole face"
    );
    assert!(paint(bare, false).is_empty(), "`content: none` draws no icon");
}

#[test]
fn clock_picker_enables_hours_inside_min_max_range() {
    let html = concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<input type="time" id="bounded" value="10:00" min="10:00" max="12:00">"#,
        r#"</body></html>"#,
    );
    let (mut world, canvas) = input_canvas(html, 300, 300);
    let bounded = node_index(&world, canvas, "#bounded");
    with_canvas_mut(&mut world, canvas, |world, state| {
        let modifiers = UIActionModifiers::default();
        assert!(picker::open(world, state, None, canvas, bounded, modifiers));
        let clock = state
            .input_picker
            .as_ref()
            .unwrap()
            .section(picker::PickerSection::Clock)
            .to_vec();
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let hours = 1;
        assert_eq!(view.value(clock[hours + 1 + 9], "aria-disabled"), Some("true"));
        assert_eq!(view.value(clock[hours + 1 + 11], "aria-disabled"), None);
    });
}

#[test]
fn clock_picker_enables_minutes_inside_min_max_range_of_the_held_hour() {
    let html = concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<input type="time" id="bounded" value="10:30" min="10:20" max="10:40">"#,
        r#"</body></html>"#,
    );
    let (mut world, canvas) = input_canvas(html, 300, 300);
    let bounded = node_index(&world, canvas, "#bounded");
    with_canvas_mut(&mut world, canvas, |world, state| {
        let modifiers = UIActionModifiers::default();
        assert!(picker::open(world, state, None, canvas, bounded, modifiers));
        let clock = state
            .input_picker
            .as_ref()
            .unwrap()
            .section(picker::PickerSection::Clock)
            .to_vec();
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let minutes = 26;
        assert_eq!(view.value(clock[minutes + 1 + 10], "aria-disabled"), Some("true"));
        assert_eq!(view.value(clock[minutes + 1 + 30], "aria-disabled"), None);
        assert_eq!(view.value(clock[minutes + 1 + 50], "aria-disabled"), Some("true"));
    });
}
