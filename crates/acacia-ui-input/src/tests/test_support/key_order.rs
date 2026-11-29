use super::*;
use acacia_window::{WindowEvent, WindowEventKind, WindowTextEvent};

/// One report a frame carries.
pub enum Report {
    Text(String),
    Down(String),
    Up(String),
    /// The pointer moving to a point, and its left button going down and up
    /// there.
    Click([f32; 2]),
}

/// What typing `letters` reports: each letter's text, then its key going down
/// and up.
pub fn typing(letters: &str) -> Vec<Report> {
    letters
        .chars()
        .flat_map(|letter| {
            let key = format!("Key{}", letter.to_ascii_uppercase());
            [
                Report::Text(letter.to_string()),
                Report::Down(key.clone()),
                Report::Up(key),
            ]
        })
        .collect()
}

/// Pressing `key` and letting it go with `held` down around it. A chord
/// commits no text.
pub fn chord(held: &[&str], key: &str) -> Vec<Report> {
    let mut reports: Vec<Report> = held
        .iter()
        .map(|name| Report::Down(name.to_string()))
        .collect();
    reports.push(Report::Down(key.to_owned()));
    reports.push(Report::Up(key.to_owned()));
    reports.extend(held.iter().rev().map(|name| Report::Up(name.to_string())));
    reports
}

pub fn tap(key: &str) -> Vec<Report> {
    chord(&[], key)
}

/// Route one frame that carries every report in `groups`, in order, with the
/// pointer resting at `at`.
pub fn one_frame(world: &mut World, at: [f32; 2], groups: &[Vec<Report>]) {
    world.resource_mut::<UiActionStream>().begin_frame();
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, at, &[]);
    for report in groups.iter().flatten() {
        let kind = match report {
            Report::Text(text) => WindowEventKind::Text(WindowTextEvent::Committed(text.clone())),
            Report::Down(key) | Report::Up(key) => WindowEventKind::KeyboardInput {
                control_path: format!("Keyboard/{key}"),
                pressed: matches!(report, Report::Down(_)),
            },
            Report::Click(point) => {
                frames.drive_pointer(PRIMARY_WINDOW_ID, *point, &["LeftButton"]);
                frames.drive_pointer(PRIMARY_WINDOW_ID, *point, &[]);
                continue;
            }
        };
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind,
        });
    }
    interaction_frame(world);
}
