//! What the remote window says back, against the real service over loopback.

use super::super::tests::{Audio, TOKEN, run_until, service};
use super::AudioRemoteWindow;

#[test]
fn the_window_connects_where_it_is_told_and_lists_what_the_game_offers() {
    let mut window = AudioRemoteWindow::default();
    assert_eq!(window.controls_text(), "", "Nothing is listed before a report");

    window.address = "somewhere".to_owned();
    window.token = TOKEN.to_owned();
    assert_eq!(
        window.connect(),
        Err("'somewhere' is not an inspection endpoint or address:port.".to_owned())
    );

    let mut audio = Audio::new();
    let game = service(TOKEN);
    let address = game.local_addr().to_string();
    window.address = format!(" {address} ");
    assert_eq!(window.connect(), Ok(format!("Connecting to {address}.")));
    run_until(&mut window.session, &mut audio, &game, "the first report", |session| {
        session.observation().is_some()
    });

    let text = window.controls_text();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"bus Music: -3 dB"), "{text}");
    assert!(lines.contains(&"bus Return: 0 dB"), "{text}");
}
