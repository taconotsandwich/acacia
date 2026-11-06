use acacia_editor::presentation::{GameViewSettings, GameViewSize};

fn fixed(width: u32, height: u32) -> GameViewSize {
    GameViewSize::Fixed { width, height }
}

#[test]
fn custom_sizes_reject_invalid_values_without_changing_the_menu() {
    let mut view = GameViewSettings::default();
    let before = view.clone();
    for (label, size) in [
        ("", fixed(512, 512)),
        ("  ", fixed(512, 512)),
        ("bad\nlabel", fixed(512, 512)),
        ("zero", fixed(0, 360)),
        ("zero", fixed(640, 0)),
        ("large", fixed(4097, 360)),
        ("large", fixed(640, 4097)),
        (
            "ratio",
            GameViewSize::Aspect {
                width: 0,
                height: 1,
            },
        ),
        (
            "ratio",
            GameViewSize::Aspect {
                width: 1,
                height: 4097,
            },
        ),
        ("free", GameViewSize::Free),
        (
            "player",
            GameViewSize::Player {
                width: 640,
                height: 360,
            },
        ),
        ("preset", fixed(1280, 720)),
        (
            "preset ratio",
            GameViewSize::Aspect {
                width: 32,
                height: 18,
            },
        ),
    ] {
        assert!(
            !view
                .upsert_custom(None, label, size)
                .unwrap_err()
                .is_empty()
        );
        assert_eq!(view, before);
    }
    assert!(
        view.upsert_custom(None, &"a".repeat(65), fixed(512, 512))
            .is_err()
    );
}

#[test]
fn custom_sizes_add_edit_remove_and_compare_ratios_by_value() {
    let mut view = GameViewSettings::default();
    let index = view.upsert_custom(None, "Square", fixed(512, 512)).unwrap();
    view.profile_index = index;
    assert_eq!(view.size((640, 360)), Some(fixed(512, 512)));
    assert_eq!(
        view.labels((640, 360)).last().unwrap(),
        "Square (512 x 512)"
    );
    assert!(
        view.upsert_custom(None, "Duplicate", fixed(512, 512))
            .is_err()
    );
    let wide = GameViewSize::Aspect {
        width: 2,
        height: 1,
    };
    let next = view.upsert_custom(None, "Wide", wide).unwrap();
    assert!(
        view.upsert_custom(
            None,
            "Equivalent",
            GameViewSize::Aspect {
                width: 8,
                height: 4
            }
        )
        .is_err()
    );
    let before = view.clone();
    assert!(view.upsert_custom(Some(index), "Duplicate", wide).is_err());
    assert_eq!(view, before, "a refused edit is atomic");
    view.upsert_custom(Some(index), "Square edited", fixed(1024, 1024))
        .unwrap();
    assert_eq!(view.profile_index, index);
    assert_eq!(view.size((640, 360)), Some(fixed(1024, 1024)));
    view.profile_index = next;
    view.remove_custom(index).unwrap();
    assert_eq!(
        view.profile_index, index,
        "removing an earlier row retains the choice"
    );
    assert_eq!(view.size((640, 360)), Some(wide));
    view.remove_custom(index).unwrap();
    assert_eq!(view.size((640, 360)), Some(GameViewSize::Free));
    assert!(view.remove_custom(0).is_err(), "presets cannot be removed");
}
