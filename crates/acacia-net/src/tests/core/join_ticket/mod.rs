use super::*;

const NOW: u64 = 1_700_000_000;
const SUBJECT: [u8; 16] = [
    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF,
];

fn time(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn key() -> JoinTicketSigningKey {
    JoinTicketSigningKey::from_bytes(0x0102_0304, &(0u8..32).collect::<Vec<_>>()).expect("key")
}

fn options(audience: &str) -> JoinTicketValidationOptions {
    JoinTicketValidationOptions::new(audience)
        .with_clock_skew(Duration::ZERO)
        .with_replay_capacity(16)
}

fn ticket(key: &JoinTicketSigningKey, nonce_start: u8) -> Vec<u8> {
    let mut nonce = [0u8; 16];
    for (index, value) in nonce.iter_mut().enumerate() {
        *value = nonce_start + index as u8;
    }
    encode_ticket(key, NOW, NOW + 30, nonce, SUBJECT, b"server-alpha", &[1, 2, 3, 4])
}

#[test]
fn wire_layout_and_tag_match_the_managed_ticket() {
    let issuer = JoinTicketIssuer::new(key(), "server-alpha").unwrap();
    let nonce = std::array::from_fn(|index| 0xA0 + index as u8);
    let ticket = issuer
        .issue_at(SUBJECT, Duration::from_secs(30), &[1, 2, 3, 4], NOW, nonce)
        .unwrap();
    let bytes = ticket.as_bytes();
    let (body, tag) = bytes.split_at(bytes.len() - JOIN_TICKET_TAG_BYTES);
    assert_eq!(&body[..4], b"ACJT");
    assert_eq!(
        hex_upper(&body[5..]),
        concat!(
            "01020304000000006553F100000000006553F11E",
            "A0A1A2A3A4A5A6A7A8A9AAABACADAEAF",
            "00112233445566778899AABBCCDDEEFF000C0004",
            "7365727665722D616C70686101020304"
        )
    );
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(key().secret()).unwrap();
    mac.update(body);
    mac.verify_slice(tag).expect("the tag authenticates the ticket body");
}

#[test]
fn issued_tickets_have_fresh_nonces_and_redeem_once() {
    let subject = Uuid::from_bytes(SUBJECT);
    let issuer = JoinTicketIssuer::new(key(), " server-alpha ").unwrap();
    let auth = JoinTicketAuthenticator::new(key(), options("\tserver-alpha ")).unwrap();
    assert_eq!([issuer.audience(), auth.audience()], ["server-alpha"; 2]);
    let first = issuer.issue(subject, Duration::from_secs(30), b"player-one").unwrap();
    let second = issuer.issue(subject, Duration::from_secs(30), b"player-one").unwrap();
    let nonce = NONCE_OFFSET..NONCE_OFFSET + JOIN_TICKET_NONCE_BYTES;
    assert_ne!(first.as_bytes()[nonce.clone()], second.as_bytes()[nonce]);

    let identity = auth.try_validate(first.as_bytes()).unwrap();
    assert_eq!(identity.subject, subject);
    assert_eq!(identity.claims, b"player-one");
    assert_eq!(identity.expires_at, first.expires_at());
    assert_eq!(identity.issued_at + Duration::from_secs(30), identity.expires_at);
    assert_eq!(first.subject(), subject);
    assert_eq!(first.audience(), "server-alpha");
    assert!(auth.try_validate(second.create_credentials().as_join_ticket()).is_ok());
    assert_eq!(
        auth.try_validate_detailed(first.as_bytes()),
        Err(JoinTicketValidationError::Replay)
    );
    assert!(!format!("{first:?}").contains("player-one"));
}

#[test]
fn an_exported_ticket_reads_back_as_credentials() {
    let issuer = JoinTicketIssuer::new(key(), "server-alpha").unwrap();
    let ticket = issuer
        .issue(Uuid::from_bytes(SUBJECT), Duration::from_secs(30), &[0xFB, 0xFF])
        .unwrap();
    let text = ticket.export_base64_url();
    assert!(
        text.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)),
        "{text}"
    );
    let credentials = crate::core::auth::NetworkCredentials::join_ticket_base64_url(&text).unwrap();
    assert_eq!(credentials.as_join_ticket(), ticket.as_bytes());

    let refused = crate::core::auth::NetworkCredentials::join_ticket_base64_url("s3cret*").unwrap_err();
    assert!(!refused.to_string().contains("s3cret"), "{refused}");
}

#[test]
fn issuer_enforces_bounds_and_rounds_fractional_lifetimes_like_managed() {
    use std::time::Duration;
    let issuer = JoinTicketIssuer::new(key(), "server-alpha").unwrap();
    assert!(JoinTicketIssuer::new(key(), "  ").is_err());
    assert!(JoinTicketIssuer::new(key(), "a".repeat(MAX_JOIN_TICKET_AUDIENCE_BYTES + 1)).is_err());
    for (subject, lifetime, claims, error) in [
        (
            [0; 16],
            Duration::from_secs(1),
            Vec::new(),
            JoinTicketIssueError::EmptySubject,
        ),
        (
            SUBJECT,
            Duration::ZERO,
            Vec::new(),
            JoinTicketIssueError::InvalidLifetime,
        ),
        (
            SUBJECT,
            Duration::from_secs(301),
            Vec::new(),
            JoinTicketIssueError::InvalidLifetime,
        ),
        (
            SUBJECT,
            Duration::from_secs(1),
            vec![0; MAX_JOIN_TICKET_CLAIMS_BYTES + 1],
            JoinTicketIssueError::ClaimsTooLarge,
        ),
    ] {
        assert_eq!(issuer.issue_detailed(subject, lifetime, &claims).unwrap_err(), error);
    }
    assert_eq!(
        issuer
            .issue_at(SUBJECT, Duration::from_secs(1), &[], u64::MAX, [1; 16])
            .unwrap_err(),
        JoinTicketIssueError::InvalidSystemClock
    );
    let ticket = issuer
        .issue_at(
            SUBJECT,
            Duration::from_nanos(1),
            &[7; MAX_JOIN_TICKET_CLAIMS_BYTES],
            NOW,
            [1; 16],
        )
        .unwrap();
    assert_eq!(ticket.expires_at(), time(NOW + 1));
    let auth = JoinTicketAuthenticator::new(key(), options("server-alpha")).unwrap();
    assert_eq!(
        auth.try_validate_at_detailed(ticket.as_bytes(), NOW)
            .unwrap()
            .claims
            .len(),
        MAX_JOIN_TICKET_CLAIMS_BYTES
    );
}

#[test]
fn validates_claims_and_fails_closed_for_mutation_expiry_and_audience() {
    let key = key();
    let ticket = ticket(&key, 0xA0);
    let auth = JoinTicketAuthenticator::new(key.clone(), options("server-alpha")).expect("authenticator");
    let identity = auth.try_validate_at_detailed(&ticket, NOW).expect("valid ticket");
    assert_eq!(identity.subject, Uuid::from_bytes(SUBJECT));
    assert_eq!([identity.issued_at, identity.expires_at], [time(NOW), time(NOW + 30)]);
    assert_eq!(identity.claims, [1, 2, 3, 4]);

    let mut mutated = ticket.clone();
    *mutated.last_mut().unwrap() ^= 0x80;
    let mutation_auth = JoinTicketAuthenticator::new(key.clone(), options("server-alpha")).unwrap();
    assert_eq!(
        mutation_auth.try_validate_at_detailed(&mutated, NOW),
        Err(JoinTicketValidationError::InvalidSignature)
    );
    let expiry_auth = JoinTicketAuthenticator::new(key.clone(), options("server-alpha")).unwrap();
    assert_eq!(
        expiry_auth.try_validate_at_detailed(&ticket, NOW + 31),
        Err(JoinTicketValidationError::OutsideValidityWindow)
    );
    let audience_auth = JoinTicketAuthenticator::new(key, options("another-server")).unwrap();
    assert_eq!(
        audience_auth.try_validate_at_detailed(&ticket, NOW),
        Err(JoinTicketValidationError::WrongAudience)
    );
}

#[test]
fn ticket_expiry_must_fit_the_signed_timestamp_range() {
    let key = key();
    let maximum = i64::MAX as u64;
    let issued = maximum - 1;
    let audience = "server-alpha";
    let authenticator = JoinTicketAuthenticator::new(key.clone(), options(audience)).unwrap();
    let in_range = encode_ticket(&key, issued, maximum, [1; 16], SUBJECT, audience.as_bytes(), &[]);
    let out_of_range = encode_ticket(&key, issued, maximum + 1, [2; 16], SUBJECT, audience.as_bytes(), &[]);

    assert_eq!(
        authenticator
            .try_validate_at_detailed(&in_range, issued)
            .unwrap()
            .expires_at,
        time(maximum)
    );
    assert_eq!(
        authenticator.try_validate_at_detailed(&out_of_range, issued),
        Err(JoinTicketValidationError::InvalidLifetime)
    );
}

#[test]
fn replay_cache_is_bounded_and_prunes_expired_entries() {
    let key = key();
    let mut validation = options("server-alpha");
    validation.replay_capacity = 1;
    let auth = JoinTicketAuthenticator::new(key.clone(), validation).unwrap();
    let first = ticket(&key, 0x10);
    let second = ticket(&key, 0x20);
    assert!(auth.try_validate_at_detailed(&first, NOW).is_ok());
    assert_eq!(
        auth.try_validate_at_detailed(&first, NOW),
        Err(JoinTicketValidationError::Replay)
    );
    assert_eq!(
        auth.try_validate_at_detailed(&second, NOW),
        Err(JoinTicketValidationError::ReplayCapacity)
    );

    let third = encode_ticket(&key, NOW + 31, NOW + 41, [0x30; 16], SUBJECT, b"server-alpha", &[]);
    assert!(auth.try_validate_at_detailed(&third, NOW + 31).is_ok());
    assert_eq!(auth.replay_len(), 1);
}

#[test]
fn replay_heap_preserves_indices_across_reordering_and_expiry() {
    let mut cache = JoinTicketReplayCache::new(4);
    for (nonce, expires_at) in [(3, 30), (1, 10), (4, 40), (2, 20)] {
        cache.try_spend([nonce; 16], expires_at, 0).expect("initial spend");
    }
    for nonce in 1..=4 {
        assert_eq!(
            cache.try_spend([nonce; 16], 50, 0),
            Err(JoinTicketValidationError::Replay)
        );
    }

    cache
        .try_spend([5; 16], 50, 11)
        .expect("the oldest expired entry should make one slot");
    assert_eq!(cache.len(), 4);
    cache
        .try_spend([2; 16], 60, 21)
        .expect("an expired nonce can be spent again");
    assert_eq!(cache.len(), 4);
    for nonce in [1, 2, 3, 4, 5] {
        let expected = if nonce == 1 {
            JoinTicketValidationError::ReplayCapacity
        } else {
            JoinTicketValidationError::Replay
        };
        assert_eq!(cache.try_spend([nonce; 16], 70, 21), Err(expected));
    }
}

#[test]
fn replay_heap_fills_the_maximum_capacity_without_growth() {
    let mut cache = JoinTicketReplayCache::new(MAX_JOIN_TICKET_REPLAY_CAPACITY);
    let heap_capacity = cache.heap.capacity();
    let map_capacity = cache.indices.capacity();
    for value in 0..MAX_JOIN_TICKET_REPLAY_CAPACITY {
        let mut nonce = [0u8; JOIN_TICKET_NONCE_BYTES];
        nonce[..8].copy_from_slice(&(value as u64).to_be_bytes());
        cache.try_spend(nonce, 100, 0).expect("cache fill");
    }
    assert_eq!(cache.len(), MAX_JOIN_TICKET_REPLAY_CAPACITY);
    assert_eq!(cache.heap.capacity(), heap_capacity);
    assert_eq!(cache.indices.capacity(), map_capacity);
    assert_eq!(
        cache.try_spend([0xFF; JOIN_TICKET_NONCE_BYTES], 101, 0),
        Err(JoinTicketValidationError::ReplayCapacity)
    );
}

#[test]
fn configuration_caps_and_debug_output_are_fail_closed_and_redacted() {
    let key = key();
    assert!(format!("{key:?}").contains("<redacted>"));
    assert!(!format!("{key:?}").contains("00010203"));

    let mut invalid = options("server-alpha");
    invalid.replay_capacity = MAX_JOIN_TICKET_REPLAY_CAPACITY + 1;
    assert!(matches!(
        JoinTicketAuthenticator::new_detailed(key, invalid),
        Err(JoinTicketConfigError::InvalidReplayCapacity)
    ));
}

#[test]
fn ticket_and_field_limits_match_managed_caps() {
    assert!(crate::core::auth::NetworkCredentials::join_ticket(vec![0; MIN_JOIN_TICKET_BYTES]).is_ok());
    assert!(crate::core::auth::NetworkCredentials::join_ticket(vec![0; MAX_JOIN_TICKET_BYTES + 1]).is_err());

    let key = key();
    let oversized_claims = encode_ticket(
        &key,
        NOW,
        NOW + 30,
        [0x40; 16],
        SUBJECT,
        b"server-alpha",
        &vec![0; MAX_JOIN_TICKET_CLAIMS_BYTES + 1],
    );
    let auth = JoinTicketAuthenticator::new(key.clone(), options("server-alpha")).unwrap();
    assert_eq!(
        auth.try_validate_at_detailed(&oversized_claims, NOW),
        Err(JoinTicketValidationError::InvalidFieldLength)
    );

    let excessive_lifetime = encode_ticket(
        &key,
        NOW,
        NOW + MAX_JOIN_TICKET_LIFETIME_SECONDS + 1,
        [0x41; 16],
        SUBJECT,
        b"server-alpha",
        &[],
    );
    assert_eq!(
        auth.try_validate_at_detailed(&excessive_lifetime, NOW),
        Err(JoinTicketValidationError::InvalidLifetime)
    );

    let mut excessive_skew = options("server-alpha");
    excessive_skew.clock_skew = Duration::from_secs(MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS + 1);
    assert!(matches!(
        JoinTicketAuthenticator::new_detailed(key, excessive_skew),
        Err(JoinTicketConfigError::ClockSkewTooLarge)
    ));
}

fn config_with(clock_skew: Duration, max_lifetime: Duration) -> Result<JoinTicketAuthenticator, JoinTicketConfigError> {
    let mut options = options("server-alpha");
    options.clock_skew = clock_skew;
    options.max_lifetime = max_lifetime;
    JoinTicketAuthenticator::new_detailed(key(), options)
}

const TICK: Duration = Duration::from_nanos(100);

#[test]
fn clock_skew_bounds_match_the_managed_validation() {
    let lifetime = Duration::from_secs(MAX_JOIN_TICKET_LIFETIME_SECONDS);
    let max_skew = Duration::from_secs(MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS);
    assert!(config_with(Duration::ZERO, lifetime).is_ok());
    assert!(config_with(TICK, lifetime).is_ok());
    assert!(config_with(max_skew - TICK, lifetime).is_ok());
    assert!(config_with(max_skew, lifetime).is_ok());
    assert!(matches!(
        config_with(max_skew + TICK, lifetime),
        Err(JoinTicketConfigError::ClockSkewTooLarge)
    ));
}

#[test]
fn max_lifetime_bounds_match_the_managed_validation() {
    let max_lifetime = Duration::from_secs(MAX_JOIN_TICKET_LIFETIME_SECONDS);
    assert!(matches!(
        config_with(Duration::ZERO, Duration::ZERO),
        Err(JoinTicketConfigError::InvalidMaximumLifetime)
    ));
    assert!(config_with(Duration::ZERO, TICK).is_ok());
    assert!(config_with(Duration::ZERO, max_lifetime - TICK).is_ok());
    assert!(config_with(Duration::ZERO, max_lifetime).is_ok());
    assert!(matches!(
        config_with(Duration::ZERO, max_lifetime + TICK),
        Err(JoinTicketConfigError::InvalidMaximumLifetime)
    ));
}

#[test]
fn fractional_max_lifetime_rounds_up_to_whole_seconds() {
    let key = key();
    let at_limit = encode_ticket(&key, NOW, NOW + 2, [0x50; 16], SUBJECT, b"server-alpha", &[]);
    let past_limit = encode_ticket(&key, NOW, NOW + 3, [0x51; 16], SUBJECT, b"server-alpha", &[]);
    let auth = config_with(Duration::ZERO, Duration::from_millis(1500)).unwrap();
    assert!(auth.try_validate_at_detailed(&at_limit, NOW).is_ok());
    assert_eq!(
        auth.try_validate_at_detailed(&past_limit, NOW),
        Err(JoinTicketValidationError::InvalidLifetime)
    );

    let one_tick = config_with(Duration::ZERO, TICK).unwrap();
    let one_second = encode_ticket(&key, NOW, NOW + 1, [0x52; 16], SUBJECT, b"server-alpha", &[]);
    let two_seconds = encode_ticket(&key, NOW, NOW + 2, [0x53; 16], SUBJECT, b"server-alpha", &[]);
    assert!(one_tick.try_validate_at_detailed(&one_second, NOW).is_ok());
    assert_eq!(
        one_tick.try_validate_at_detailed(&two_seconds, NOW),
        Err(JoinTicketValidationError::InvalidLifetime)
    );
}

#[test]
fn fractional_clock_skew_rounds_up_to_whole_seconds() {
    let key = key();
    let auth = config_with(Duration::from_millis(500), Duration::from_secs(60)).unwrap();
    let one_ahead = encode_ticket(&key, NOW + 1, NOW + 31, [0x60; 16], SUBJECT, b"server-alpha", &[]);
    let two_ahead = encode_ticket(&key, NOW + 2, NOW + 32, [0x61; 16], SUBJECT, b"server-alpha", &[]);
    assert!(auth.try_validate_at_detailed(&one_ahead, NOW).is_ok());
    assert_eq!(
        auth.try_validate_at_detailed(&two_ahead, NOW),
        Err(JoinTicketValidationError::OutsideValidityWindow)
    );

    let expired_one = encode_ticket(&key, NOW - 31, NOW - 1, [0x62; 16], SUBJECT, b"server-alpha", &[]);
    let expired_two = encode_ticket(&key, NOW - 32, NOW - 2, [0x63; 16], SUBJECT, b"server-alpha", &[]);
    assert!(auth.try_validate_at_detailed(&expired_one, NOW).is_ok());
    assert_eq!(
        auth.try_validate_at_detailed(&expired_two, NOW),
        Err(JoinTicketValidationError::OutsideValidityWindow)
    );
}

fn hex_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0F) as usize] as char);
    }
    output
}

#[test]
fn a_ticket_gives_its_dates_in_the_seconds_it_holds() {
    let auth = JoinTicketAuthenticator::new(key(), options("server-alpha")).unwrap();
    let identity = auth.try_validate_at_detailed(&ticket(&key(), 1), NOW).unwrap();
    assert_eq!(crate::engine::join_ticket_unix_seconds(&identity), (NOW, NOW + 30));
}
