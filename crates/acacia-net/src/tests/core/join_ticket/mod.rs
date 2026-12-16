use super::*;

const NOW: u64 = 1_700_000_000;
const SUBJECT: [u8; 16] = [
    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF,
];

fn key() -> JoinTicketSigningKey {
    JoinTicketSigningKey::from_bytes(0x0102_0304, &(0u8..32).collect::<Vec<_>>()).expect("key")
}

fn options(audience: &[u8]) -> JoinTicketValidationOptions {
    JoinTicketValidationOptions {
        audience: audience.to_vec(),
        clock_skew_seconds: 0,
        max_lifetime_seconds: MAX_JOIN_TICKET_LIFETIME_SECONDS,
        replay_capacity: 16,
    }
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
        .issue_at(SUBJECT, std::time::Duration::from_secs(30), &[1, 2, 3, 4], NOW, nonce)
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
    let issuer = JoinTicketIssuer::new(key(), " server-alpha ").unwrap();
    let auth = JoinTicketAuthenticator::new(key(), options(b"server-alpha")).unwrap();
    let first = issuer
        .issue(SUBJECT, std::time::Duration::from_secs(30), b"player-one")
        .unwrap();
    let second = issuer
        .issue(SUBJECT, std::time::Duration::from_secs(30), b"player-one")
        .unwrap();
    assert_ne!(first.identity().nonce, second.identity().nonce);
    assert_eq!(auth.try_validate(first.as_bytes()).unwrap(), *first.identity());
    assert_eq!(
        auth.try_validate(second.create_credentials().as_join_ticket()).unwrap(),
        *second.identity()
    );
    assert_eq!(
        auth.try_validate(first.as_bytes()),
        Err(JoinTicketValidationError::Replay)
    );
    assert_eq!(first.identity().expires_at - first.identity().issued_at, 30);
    assert!(!format!("{first:?}").contains("player-one"));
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
        assert_eq!(issuer.issue(subject, lifetime, &claims).unwrap_err(), error);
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
    assert_eq!(ticket.identity().expires_at, NOW + 1);
    let auth = JoinTicketAuthenticator::new(key(), options(b"server-alpha")).unwrap();
    assert_eq!(
        auth.try_validate_at(ticket.as_bytes(), NOW).unwrap().claims.len(),
        MAX_JOIN_TICKET_CLAIMS_BYTES
    );
}

#[test]
fn validates_claims_and_fails_closed_for_mutation_expiry_and_audience() {
    let key = key();
    let ticket = ticket(&key, 0xA0);
    let auth = JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha")).expect("authenticator");
    let identity = auth.try_validate_at(&ticket, NOW).expect("valid ticket");
    assert_eq!(identity.subject, SUBJECT);
    assert_eq!(identity.claims, [1, 2, 3, 4]);

    let mut mutated = ticket.clone();
    *mutated.last_mut().unwrap() ^= 0x80;
    let mutation_auth = JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha")).unwrap();
    assert_eq!(
        mutation_auth.try_validate_at(&mutated, NOW),
        Err(JoinTicketValidationError::InvalidSignature)
    );
    let expiry_auth = JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha")).unwrap();
    assert_eq!(
        expiry_auth.try_validate_at(&ticket, NOW + 31),
        Err(JoinTicketValidationError::OutsideValidityWindow)
    );
    let audience_auth = JoinTicketAuthenticator::new(key, options(b"another-server")).unwrap();
    assert_eq!(
        audience_auth.try_validate_at(&ticket, NOW),
        Err(JoinTicketValidationError::WrongAudience)
    );
}

#[test]
fn ticket_expiry_must_fit_the_signed_timestamp_range() {
    let key = key();
    let maximum = i64::MAX as u64;
    let issued = maximum - 1;
    let audience = b"server-alpha";
    let authenticator = JoinTicketAuthenticator::new(key.clone(), options(audience)).unwrap();
    let in_range = encode_ticket(&key, issued, maximum, [1; 16], SUBJECT, audience, &[]);
    let out_of_range = encode_ticket(&key, issued, maximum + 1, [2; 16], SUBJECT, audience, &[]);

    assert_eq!(
        authenticator.try_validate_at(&in_range, issued).unwrap().expires_at,
        maximum
    );
    assert_eq!(
        authenticator.try_validate_at(&out_of_range, issued),
        Err(JoinTicketValidationError::InvalidLifetime)
    );
}

#[test]
fn replay_cache_is_bounded_and_prunes_expired_entries() {
    let key = key();
    let mut validation = options(b"server-alpha");
    validation.replay_capacity = 1;
    let auth = JoinTicketAuthenticator::new(key.clone(), validation).unwrap();
    let first = ticket(&key, 0x10);
    let second = ticket(&key, 0x20);
    assert!(auth.try_validate_at(&first, NOW).is_ok());
    assert_eq!(
        auth.try_validate_at(&first, NOW),
        Err(JoinTicketValidationError::Replay)
    );
    assert_eq!(
        auth.try_validate_at(&second, NOW),
        Err(JoinTicketValidationError::ReplayCapacity)
    );

    let third = encode_ticket(&key, NOW + 31, NOW + 41, [0x30; 16], SUBJECT, b"server-alpha", &[]);
    assert!(auth.try_validate_at(&third, NOW + 31).is_ok());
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

    let mut invalid = options(b"server-alpha");
    invalid.replay_capacity = MAX_JOIN_TICKET_REPLAY_CAPACITY + 1;
    assert!(matches!(
        JoinTicketAuthenticator::new(key, invalid),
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
    let auth = JoinTicketAuthenticator::new(key.clone(), options(b"server-alpha")).unwrap();
    assert_eq!(
        auth.try_validate_at(&oversized_claims, NOW),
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
        auth.try_validate_at(&excessive_lifetime, NOW),
        Err(JoinTicketValidationError::InvalidLifetime)
    );

    let mut excessive_skew = options(b"server-alpha");
    excessive_skew.clock_skew_seconds = MAX_JOIN_TICKET_CLOCK_SKEW_SECONDS + 1;
    assert!(matches!(
        JoinTicketAuthenticator::new(key, excessive_skew),
        Err(JoinTicketConfigError::ClockSkewTooLarge)
    ));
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
