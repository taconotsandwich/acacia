use super::console_level_rank;

#[test]
fn console_level_rank_accepts_only_canonical_levels() {
    assert_eq!(console_level_rank("Info"), Some(1));
    assert_eq!(console_level_rank("Warn"), Some(2));
    assert_eq!(console_level_rank("Error"), Some(3));
    assert_eq!(console_level_rank("Unknown"), None);
}
