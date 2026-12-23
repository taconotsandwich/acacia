use super::*;

const SIDES: [Side; 2] = [Side::Player, Side::Client];

fn frame(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

#[test]
fn a_leaving_connection_detaches_only_itself() {
    for side in SIDES {
        let hub = Arc::default();
        let older = Attachment::new(&hub, side);
        let newer = Attachment::new(&hub, side);
        drop(older);
        lock(&hub).forward(side, frame("after"));
        assert_eq!(newer.frames.try_recv(), Ok(frame("after")), "{side:?}");

        drop(newer);
        assert!(lock(&hub).peer(side).is_none(), "{side:?}");
    }
}

#[test]
fn a_newer_connection_replaces_the_older_one_and_gets_the_frames() {
    for side in SIDES {
        let hub = Arc::default();
        let older = Attachment::new(&hub, side);
        lock(&hub).forward(side, frame("before"));
        let newer = Attachment::new(&hub, side);
        lock(&hub).forward(side, frame("after"));

        assert_eq!(older.frames.try_recv(), Ok(frame("before")), "{side:?}");
        assert_eq!(older.frames.try_recv(), Err(TryRecvError::Disconnected), "{side:?}");
        assert_eq!(newer.frames.try_recv(), Ok(frame("after")), "{side:?}");
        assert_eq!(newer.frames.try_recv(), Err(TryRecvError::Empty), "{side:?}");
    }
}

#[test]
fn a_connection_that_leaves_one_side_leaves_the_other_attached() {
    let hub = Arc::default();
    let player = Attachment::new(&hub, Side::Player);
    let client = Attachment::new(&hub, Side::Client);
    client.forward(frame("request"));
    player.forward(frame("reply"));
    assert_eq!(player.frames.try_recv(), Ok(frame("request")));
    assert_eq!(client.frames.try_recv(), Ok(frame("reply")));

    drop(client);
    lock(&hub).forward(Side::Player, frame("more"));
    assert_eq!(player.frames.try_recv(), Ok(frame("more")));
}

#[test]
fn frames_wait_for_the_next_player_up_to_a_limit_and_never_for_a_client() {
    let hub = Arc::default();
    drop(Attachment::new(&hub, Side::Player));
    for index in 0..=MAX_PENDING_FRAMES {
        lock(&hub).forward(Side::Player, frame(&index.to_string()));
    }
    let player = Attachment::new(&hub, Side::Player);
    let waited: Vec<_> = player.frames.try_iter().collect();
    let expected: Vec<_> = (0..MAX_PENDING_FRAMES).map(|index| frame(&index.to_string())).collect();
    assert_eq!(waited, expected);

    lock(&hub).forward(Side::Client, frame("lost"));
    let client = Attachment::new(&hub, Side::Client);
    assert_eq!(client.frames.try_recv(), Err(TryRecvError::Empty));
}
