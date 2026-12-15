use std::sync::mpsc;
use std::time::Instant;

use super::*;
use acacia_audio_core::AudioInputPermission;

fn heard(watched: &Watched<AudioInputPermission>, answer: &Answer<AudioInputPermission>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while watched.latest() != *answer {
        assert!(Instant::now() < deadline, "{answer:?} never arrived");
        std::thread::yield_now();
    }
}

#[test]
fn a_read_does_not_wait_for_the_system_and_hears_what_it_says_next() {
    let (say, said) = mpsc::channel();
    say.send(Ok(AudioInputPermission::Undetermined)).unwrap();
    let watched = Watched::start(
        move || {
            said.recv()
                .unwrap_or_else(|error| Err(PermissionError::QueryFailed(error.to_string())))
        },
        Duration::ZERO,
    );

    // The watcher is now inside a call the system has not answered, for as long
    // as this test says nothing. A read that waited for it would never return.
    assert_eq!(watched.latest(), Ok(AudioInputPermission::Undetermined));

    let granted = Ok(AudioInputPermission::Granted);
    say.send(granted.clone()).unwrap();
    heard(&watched, &granted);

    let refused = Err(PermissionError::QueryFailed("no answer".to_owned()));
    say.send(refused.clone()).unwrap();
    heard(&watched, &refused);
}
