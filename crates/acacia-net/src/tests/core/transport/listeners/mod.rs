use super::*;
use crate::{
    JoinTicketAuthenticator, JoinTicketIssuer, JoinTicketSigningKey, JoinTicketValidationOptions,
};
use std::time::Duration;

#[test]
fn incomplete_listener_start_does_not_consume_join_tickets() {
    let key = JoinTicketSigningKey::from_bytes(7, &[9; 32]).unwrap();
    let issuer = JoinTicketIssuer::new(key.clone(), "listener-test").unwrap();
    let ticket = issuer.issue([1; 16], Duration::from_secs(60), &[]).unwrap();
    let admission = ListenerAdmission {
        active: AtomicBool::new(false),
        authenticator: Arc::new(
            JoinTicketAuthenticator::new(
                key,
                JoinTicketValidationOptions::new(b"listener-test".to_vec()),
            )
            .unwrap(),
        ),
    };
    let address = "127.0.0.1:12345".parse().unwrap();
    assert!(matches!(
        admission.authorize(address, ticket.as_bytes()),
        AuthResult::Reject(_)
    ));
    admission.active.store(true, Ordering::Release);
    assert!(matches!(
        admission.authorize(address, ticket.as_bytes()),
        AuthResult::Accept(_)
    ));
    assert!(matches!(
        admission.authorize(address, ticket.as_bytes()),
        AuthResult::Reject(_)
    ));
}
