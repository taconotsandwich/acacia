#[cfg(unix)]
use std::process::Command;
use std::time::Duration;

use super::LineChannel;

#[test]
#[cfg(unix)]
fn close_after_shutdown_exchange_sends_no_extra_frame_and_preserves_exit_status() {
    let mut command = Command::new("/bin/sh");
    command.arg("-c").arg(
        "IFS= read -r request; test \"$request\" = shutdown || exit 18; \
         printf 'bye\\n'; if IFS= read -r extra; then exit 19; fi; exit 7",
    );
    let mut channel = LineChannel::spawn(&mut command, Duration::from_secs(2)).unwrap();
    assert_eq!(
        channel.exchange("shutdown\n".to_owned()).unwrap(),
        ("bye\n".to_owned(), true)
    );
    let status = channel.close(None).unwrap().unwrap();
    assert_eq!(status.code(), Some(7));
    assert_eq!(channel.close(None).unwrap(), Some(status));
    assert!(channel.exchange("again\n".to_owned()).is_err());
}

#[test]
#[cfg(unix)]
fn final_partial_frame_is_returned_for_the_callers_protocol_validation() {
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg("IFS= read -r request; printf 'partial'; exit 0");
    let mut channel = LineChannel::spawn(&mut command, Duration::from_secs(2)).unwrap();
    assert_eq!(
        channel.exchange("request\n".to_owned()).unwrap(),
        ("partial".to_owned(), false)
    );
    assert!(channel.close(None).unwrap().unwrap().success());
}

#[test]
fn unterminated_response_flood_is_bounded_and_retires_the_channel() {
    let mut channel = LineChannel::over_transport(
        std::io::repeat(b'x'),
        std::io::sink(),
        Duration::from_secs(2),
    );
    let failure = channel.exchange("request\n".to_owned()).unwrap_err();
    assert!(
        failure.contains("response frame exceeded the 16777216-byte limit"),
        "{failure}"
    );
    assert!(!failure.contains("cleanup failed"), "{failure}");
    assert_eq!(channel.exchange("retry\n".to_owned()).unwrap_err(), failure);
    assert!(channel.close(None).is_ok());
}
