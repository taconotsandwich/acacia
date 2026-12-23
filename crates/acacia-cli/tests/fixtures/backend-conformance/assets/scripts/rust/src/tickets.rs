use std::time::Duration;

use acacia::http::{HttpResponse, StatusCode};
use acacia::networking::{JoinTicketIssuer, JoinTicketSigningKey};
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

/// Lets a page of `origin` read the response when `allowed`, the comma-separated value of
/// `net.ws.origins`, names it.
pub fn with_cors(mut response: HttpResponse, origin: Option<&str>, allowed: &str) -> HttpResponse {
    let Some(origin) = origin else {
        return response;
    };
    if allowed
        .split(',')
        .any(|candidate| candidate.trim() == origin)
    {
        response
            .headers
            .insert("access-control-allow-origin", origin)
            .unwrap();
        for (name, value) in [
            ("vary", "Origin"),
            ("access-control-allow-methods", "POST"),
            ("access-control-allow-headers", "Content-Type"),
        ] {
            response.headers.insert(name, value).unwrap();
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia::networking::{JoinTicketAuthenticator, JoinTicketValidationOptions};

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

    #[test]
    fn only_an_allowed_origin_may_read_the_ticket() {
        let allowed = "https://127.0.0.1:4433, https://game.test";
        let headers = |origin| {
            let response = with_cors(HttpResponse::new(StatusCode::OK, ""), origin, allowed);
            [
                "access-control-allow-origin",
                "vary",
                "access-control-allow-methods",
                "access-control-allow-headers",
            ]
            .map(|name| response.headers.get(name).map(str::to_owned))
        };
        for origin in ["https://127.0.0.1:4433", "https://game.test"] {
            assert_eq!(
                headers(Some(origin)),
                [origin, "Origin", "POST", "Content-Type"].map(|value| Some(value.to_owned()))
            );
        }
        for origin in [None, Some("https://other.test"), Some("")] {
            assert_eq!(headers(origin), [const { None }; 4]);
        }
    }
}
