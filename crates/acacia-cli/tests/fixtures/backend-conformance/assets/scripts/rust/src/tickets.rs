use std::time::Duration;

use acacia_http_server::{HttpResponse, StatusCode};
use acacia_net::{JoinTicketIssuer, JoinTicketSigningKey};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use serde_json::{json, Value};

pub const AUDIENCE: &str = "acacia-backend-conformance";

#[derive(Clone)]
pub struct Tickets {
    issuer: JoinTicketIssuer,
    certificate: String,
}

impl Tickets {
    pub fn new(key: JoinTicketSigningKey, certificate: &[u8]) -> Self {
        Self {
            issuer: JoinTicketIssuer::new(key, AUDIENCE).expect("ticket issuer"),
            certificate: STANDARD.encode(certificate),
        }
    }

    pub fn issue(&self, body: &[u8]) -> HttpResponse {
        let request: Value = match serde_json::from_slice(body) {
            Ok(request) => request,
            Err(_) => return HttpResponse::new(StatusCode::BAD_REQUEST, "invalid ticket request"),
        };
        let Some(nonce) = request.get("ClientNonce").and_then(Value::as_u64) else {
            return HttpResponse::new(
                StatusCode::BAD_REQUEST,
                "ClientNonce must be an unsigned integer",
            );
        };
        let subject = uuid::Uuid::new_v4();
        let ticket = self
            .issuer
            .issue(
                subject.into_bytes(),
                Duration::from_secs(90),
                &nonce.to_le_bytes(),
            )
            .expect("bounded fixture ticket");
        HttpResponse::json(
            StatusCode::OK,
            json!({
                "Ticket": URL_SAFE_NO_PAD.encode(ticket.as_bytes()),
                "Subject": subject.to_string(),
                "Audience": AUDIENCE,
                "PinnedCertificate": self.certificate,
            })
            .to_string(),
        )
    }
}

pub fn with_cors(mut response: HttpResponse, request: &acacia_http_server::HttpRequest) -> HttpResponse {
    let Some(origin) = request
        .headers
        .get("origin")
        .and_then(|value| value.to_str().ok())
    else {
        return response;
    };
    let allowed = std::env::var("ACACIA_CONFORMANCE_BROWSER_ORIGINS").unwrap_or_default();
    if allowed.split(',').any(|candidate| candidate == origin) {
        response
            .headers
            .insert("access-control-allow-origin", origin.parse().unwrap());
        for (name, value) in [
            ("vary", "Origin"),
            ("access-control-allow-methods", "POST"),
            ("access-control-allow-headers", "Content-Type"),
        ] {
            response.headers.insert(name, value.parse().unwrap());
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_net::{JoinTicketAuthenticator, JoinTicketValidationOptions};

    #[test]
    fn http_ticket_preserves_full_width_claims_and_authenticates_once() {
        let key = JoinTicketSigningKey::from_bytes(1, &[7; 32]).unwrap();
        let service = Tickets::new(key.clone(), &[1, 2, 3]);
        let response = service.issue(br#"{"ClientNonce":18446744073709551615}"#);
        assert_eq!(response.status, StatusCode::OK);
        let body: Value = serde_json::from_slice(&response.body).unwrap();
        let token = URL_SAFE_NO_PAD
            .decode(body["Ticket"].as_str().unwrap())
            .unwrap();
        assert_eq!(body["PinnedCertificate"], "AQID");
        assert_eq!(body["Audience"], AUDIENCE);
        let auth = JoinTicketAuthenticator::new(
            key,
            JoinTicketValidationOptions::new(AUDIENCE.as_bytes().to_vec()),
        )
        .unwrap();
        let identity = auth.try_validate(&token).unwrap();
        assert_eq!(identity.claims, u64::MAX.to_le_bytes());
        assert_eq!(
            uuid::Uuid::from_bytes(identity.subject).to_string(),
            body["Subject"]
        );
        assert!(auth.try_validate(&token).is_err());
        assert_eq!(
            service.issue(br#"{"ClientNonce":-1}"#).status,
            StatusCode::BAD_REQUEST
        );
    }
}
