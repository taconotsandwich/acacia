use super::*;

fn minmax(first_child: u32) -> UiTrack {
    UiTrack {
        first_child,
        child_count: 2,
        ..UiTrack::simple(UiTrackKind::MinMax)
    }
}

fn repeat(first_child: u32, child_count: u32, data: UiTrackRepeatData) -> UiTrack {
    UiTrack {
        first_child,
        child_count,
        repeat: UiTrackRepeat::new(data),
        ..UiTrack::simple(UiTrackKind::Repeat)
    }
}

fn fit() -> UiTrack {
    UiTrack {
        value: UiLengthPercentage::percent(50.0),
        ..UiTrack::simple(UiTrackKind::FitContent)
    }
}

fn px(value: f32) -> UiTrack {
    UiTrack::length(UiLengthPercentage::px(value))
}

fn declaration(
    name: &str,
    values: &[UiTrack],
) -> Result<crate::property::CssProperty, UiValueRefusal> {
    let mut arena = Vec::new();
    let reference = list(&mut arena, values);
    descriptor_by_name(name).unwrap().declaration_from_value(
        &UiPropertyValue::new(UiPropertyValueData::TrackList(reference)),
        &arena,
    )
}

#[test]
fn flat_composite_tracks_share_the_authored_sizing_model() {
    let mut arena = Vec::new();
    let reference = list(
        &mut arena,
        &[
            repeat(2, 2, UiTrackRepeatData::Count(3)),
            px(10.0),
            minmax(4),
            fit(),
            px(20.0),
            UiTrack::fraction(1.0),
        ],
    );
    for name in ["grid-template-columns", "grid-template-rows"] {
        equivalent(
            name,
            UiPropertyValueData::TrackList(reference),
            &arena,
            "repeat(3, minmax(20px, 1fr) fit-content(50%)) 10px",
        );
    }
    let reference = list(
        &mut arena,
        &[minmax(2), fit(), px(20.0), UiTrack::fraction(1.0)],
    );
    for name in ["grid-auto-columns", "grid-auto-rows"] {
        equivalent(
            name,
            UiPropertyValueData::TrackList(reference),
            &arena,
            "minmax(20px, 1fr) fit-content(50%)",
        );
    }
    for (count, spelling) in [
        (UiTrackRepeatData::AutoFill, "auto-fill"),
        (UiTrackRepeatData::AutoFit, "auto-fit"),
    ] {
        let reference = list(
            &mut arena,
            &[
                repeat(1, 1, count),
                minmax(2),
                px(20.0),
                UiTrack::fraction(1.0),
                px(10.0),
            ],
        );
        equivalent(
            "grid-template-columns",
            UiPropertyValueData::TrackList(reference),
            &arena,
            &format!("repeat({spelling}, minmax(20px, 1fr)) 10px"),
        );
    }
}

#[test]
fn malformed_flat_tracks_and_invalid_grid_grammar_are_refused() {
    let cases = [
        vec![repeat(0, 1, UiTrackRepeatData::Count(2))],
        vec![
            px(10.0),
            repeat(2, 1, UiTrackRepeatData::Count(2)),
            repeat(1, 1, UiTrackRepeatData::Count(2)),
        ],
        vec![
            repeat(1, 1, UiTrackRepeatData::Count(2)),
            repeat(0, 1, UiTrackRepeatData::Count(2)),
        ],
        vec![repeat(u32::MAX, 1, UiTrackRepeatData::Count(2))],
        vec![minmax(1), UiTrack::fraction(1.0), px(20.0)],
        vec![minmax(1), px(20.0), fit()],
        vec![
            repeat(1, 1, UiTrackRepeatData::Count(2)),
            repeat(2, 1, UiTrackRepeatData::Count(2)),
            px(20.0),
        ],
        vec![repeat(1, 1, UiTrackRepeatData::Count(65536)), px(20.0)],
        vec![repeat(1, 1, UiTrackRepeatData::Count(10001)), px(20.0)],
        vec![
            repeat(1, 1, UiTrackRepeatData::Count(10000)),
            px(20.0),
            px(20.0),
        ],
        vec![
            repeat(1, 2, UiTrackRepeatData::Count(65535)),
            px(20.0),
            px(20.0),
        ],
        vec![
            repeat(1, 1, UiTrackRepeatData::AutoFill),
            UiTrack::fraction(1.0),
        ],
        vec![repeat(1, 1, UiTrackRepeatData::AutoFill), fit()],
        vec![
            repeat(2, 1, UiTrackRepeatData::AutoFit),
            repeat(3, 1, UiTrackRepeatData::AutoFill),
            px(20.0),
            px(20.0),
        ],
        vec![
            repeat(1, 1, UiTrackRepeatData::AutoFit),
            px(20.0),
            UiTrack::fraction(1.0),
        ],
        vec![px(-1.0)],
    ];
    for values in cases {
        assert!(
            declaration("grid-template-columns", &values).is_err(),
            "{values:?}"
        );
    }
    assert!(declaration("grid-template-columns", &[]).is_ok());
    assert!(
        declaration(
            "grid-template-columns",
            &[repeat(1, 1, UiTrackRepeatData::Count(10000)), px(20.0)]
        )
        .is_ok()
    );
    for name in ["grid-auto-columns", "grid-auto-rows"] {
        assert!(declaration(name, &[]).is_err());
        assert!(declaration(name, &[repeat(1, 1, UiTrackRepeatData::Count(2)), px(20.0)]).is_err());
    }
}
