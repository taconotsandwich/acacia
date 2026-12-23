use std::io::{Cursor, Read};

use super::{HeldLines, MAX_STDERR_LINE_BYTES, MAX_STDERR_LINES, StderrLines, read_lines};

fn lines(of: &[&str]) -> StderrLines {
    StderrLines {
        lines: of.iter().map(|line| (*line).to_owned()).collect(),
        discarded: 0,
    }
}

#[test]
fn each_line_is_passed_on_and_held_in_order_until_it_is_taken() {
    let held = HeldLines::default();
    let mut echo = Vec::new();

    read_lines(Cursor::new("first\n\nsecond\r\nlast words"), &mut echo, &held);

    assert_eq!(
        String::from_utf8(echo).unwrap(),
        "first\n\nsecond\r\nlast words\n",
        "a last line without an end gets one, so what this process prints next starts a line of its own"
    );
    assert_eq!(held.take(), lines(&["first", "", "second", "last words"]));
    assert_eq!(held.take(), StderrLines::default());
}

#[test]
fn bytes_that_are_no_text_are_passed_on_as_they_are_and_read_as_replacements() {
    let held = HeldLines::default();
    let mut echo = Vec::new();

    read_lines(Cursor::new(b"broken \xff text\n"), &mut echo, &held);

    assert_eq!(echo, b"broken \xff text\n");
    assert_eq!(held.take(), lines(&["broken \u{fffd} text"]));
}

#[test]
fn a_line_without_an_end_arrives_in_bounded_pieces() {
    let held = HeldLines::default();
    let flood = "x".repeat(MAX_STDERR_LINE_BYTES + 1);

    read_lines(Cursor::new(flood), std::io::sink(), &held);

    let taken = held.take();
    let lengths: Vec<usize> = taken.lines.iter().map(String::len).collect();
    assert_eq!(lengths, [MAX_STDERR_LINE_BYTES, 1]);
}

#[test]
fn lines_nobody_takes_make_room_for_the_newest_and_are_counted() {
    let held = HeldLines::default();
    let written: String = (0..MAX_STDERR_LINES + 2).map(|line| format!("{line}\n")).collect();

    read_lines(Cursor::new(written), std::io::sink(), &held);

    let taken = held.take();
    assert_eq!(taken.discarded, 2);
    assert_eq!(taken.lines.len(), MAX_STDERR_LINES);
    assert_eq!(taken.lines.first().map(String::as_str), Some("2"));
    assert_eq!(held.take().discarded, 0);
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::ConnectionReset.into())
    }
}

#[test]
fn a_stream_that_fails_ends_with_the_part_of_a_line_it_got_to() {
    let held = HeldLines::default();

    read_lines(Cursor::new("half a li").chain(Failing), std::io::sink(), &held);

    assert_eq!(held.take(), lines(&["half a li"]));
}

#[cfg(unix)]
mod ending {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use super::super::{HeldLines, StderrReader};
    use super::lines;
    use crate::LineChannelCleanupError;

    fn reader_on(worker: JoinHandle<()>) -> StderrReader {
        StderrReader {
            held: HeldLines::default(),
            worker: Some(worker),
            childs_end: UnixStream::pair().unwrap().0,
        }
    }

    #[test]
    fn a_finished_reader_has_read_all_that_was_written_while_the_stream_is_still_open() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut other_holder = theirs.try_clone().unwrap();
        other_holder.write_all(b"one\ntwo").unwrap();
        let mut reader = StderrReader::start(ours, theirs);

        reader.finish_until(Instant::now() + Duration::from_secs(5)).unwrap();

        assert_eq!(reader.take(), lines(&["one", "two"]));
        assert!(
            other_holder.write_all(b"late\n").is_err(),
            "nothing reads what a holder that outlives the child writes"
        );
        reader.finish_until(Instant::now()).unwrap();
    }

    #[test]
    fn a_reader_that_does_not_end_is_reported_once_the_deadline_passes() {
        let (release, wait) = mpsc::channel::<()>();
        let mut reader = reader_on(std::thread::spawn(move || {
            let _ = wait.recv();
        }));

        let outcome = reader.finish_until(Instant::now());

        assert!(
            matches!(outcome, Err(LineChannelCleanupError::StderrReaderBlocked)),
            "{outcome:?}"
        );
        drop(release);
    }

    #[test]
    fn a_reader_that_panicked_is_reported() {
        let mut reader = reader_on(std::thread::spawn(|| panic!("stderr reader failed")));

        let outcome = reader.finish_until(Instant::now() + Duration::from_secs(5));

        assert!(
            matches!(outcome, Err(LineChannelCleanupError::StderrReaderPanicked)),
            "{outcome:?}"
        );
    }
}
