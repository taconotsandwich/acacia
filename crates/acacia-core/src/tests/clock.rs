use super::*;

#[test]
fn builtins_match_expected_names() {
    assert_eq!(ClockId::GAME.as_str(), "game");
    assert!(ClockId::GAME.is_game());
    assert!(!ClockId::GAME.is_real());

    assert_eq!(ClockId::REAL.as_str(), "real");
    assert!(ClockId::REAL.is_real());
    assert!(!ClockId::REAL.is_game());
    assert_eq!(ClockId::default(), ClockId::GAME);
}

#[test]
fn clocks_order_by_name() {
    let ui = ClockId::new("ui").unwrap();
    assert_eq!(ClockId::GAME.partial_cmp(&ClockId::REAL), Some(Ordering::Less));
    assert_eq!(ui.partial_cmp(&ClockId::REAL), Some(Ordering::Greater));
    assert_eq!(ui.partial_cmp(&ClockId::new("ui").unwrap()), Some(Ordering::Equal));
    assert!(ClockId::GAME < ClockId::REAL);
    assert!(ui > ClockId::REAL);
}

#[test]
fn validates_names_and_bounds() {
    assert_eq!(ClockId::new(""), Err(ClockIdError::Empty));
    assert_eq!(ClockId::new(" ui"), Err(ClockIdError::InvalidName));
    assert_eq!(ClockId::new("ui "), Err(ClockIdError::InvalidName));
    assert_eq!(ClockId::new("a\0b"), Err(ClockIdError::InvalidName));
    let max = "a".repeat(MAX_CLOCK_NAME_LEN);
    assert_eq!(ClockId::new(&max).unwrap().as_str(), max);
    let over = "a".repeat(MAX_CLOCK_NAME_LEN + 1);
    assert_eq!(
        ClockId::new(&over),
        Err(ClockIdError::TooLong {
            len: MAX_CLOCK_NAME_LEN + 1
        })
    );
}
