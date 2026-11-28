use super::key_order::Report;

/// `key` going down `times` times with no release between: a press, then a
/// repeat for each time after the first.
pub fn presses(key: &str, times: usize) -> Vec<Report> {
    (0..times).map(|_| Report::Down(key.to_owned())).collect()
}
