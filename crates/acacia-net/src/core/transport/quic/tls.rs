use super::*;

#[derive(Debug)]
struct PinnedCertificateVerifier {
    expected_certificate_der: Vec<u8>,
    inner: Arc<rustls::client::WebPkiServerVerifier>,
}

impl rustls::client::danger::ServerCertVerifier for PinnedCertificateVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if end_entity.as_ref() != self.expected_certificate_der {
            return Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ));
        }
        self.inner
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[derive(Debug)]
struct SingleCertificateResolver(Arc<rustls::sign::CertifiedKey>);

impl rustls::server::ResolvesServerCert for SingleCertificateResolver {
    fn resolve(
        &self,
        _client_hello: rustls::server::ClientHello<'_>,
    ) -> Option<Arc<rustls::sign::CertifiedKey>> {
        Some(self.0.clone())
    }
}

pub(super) fn make_server_config(
    identity: &QuicServerIdentity,
) -> Result<ServerConfig, TransportError> {
    let certificates = identity
        .certificate_chain_der
        .iter()
        .cloned()
        .map(CertificateDer::from)
        .collect::<Vec<_>>();

    // Rustls' ring signing-key loader only borrows the DER during parsing.
    // Keep the sole temporary copy in `Zeroizing` so it is wiped as soon as
    // the opaque signing key has been constructed.
    let key_bytes = Zeroizing::new(identity.private_key_der().to_vec());
    let key_der = PrivateKeyDer::try_from(key_bytes.as_slice())
        .map_err(|error| TransportError::Other(format!("private key: {error:?}")))?;
    let signing_key = rustls::crypto::ring::sign::any_supported_type(&key_der)
        .map_err(|error| TransportError::Other(format!("server private key: {error}")))?;
    drop(key_der);
    drop(key_bytes);
    let certified_key = rustls::sign::CertifiedKey::new(certificates, signing_key);
    certified_key
        .keys_match()
        .map_err(|error| TransportError::Other(format!("server TLS identity: {error}")))?;

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut rustls_cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| TransportError::Other(format!("rustls: {error}")))?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertificateResolver(Arc::new(certified_key))));
    rustls_cfg.alpn_protocols = vec![QUIC_ALPN_PROTOCOL.to_vec()];

    let quic_crypto = QuicServerConfig::try_from(rustls_cfg)
        .map_err(|error| TransportError::Other(format!("quic server cfg: {error}")))?;
    let mut server_cfg = ServerConfig::with_crypto(Arc::new(quic_crypto));
    let mut transport = quinn::TransportConfig::default();
    // Do NOT set max_concurrent_uni_streams(0) (friction-b regression).
    transport.max_concurrent_uni_streams(64u32.into());
    transport.max_concurrent_bidi_streams(64u32.into());
    server_cfg.transport_config(Arc::new(transport));
    Ok(server_cfg)
}

fn root_store_from_der(certificates: &[Vec<u8>]) -> Result<rustls::RootCertStore, TransportError> {
    let mut roots = rustls::RootCertStore::empty();
    for (index, certificate) in certificates.iter().enumerate() {
        roots
            .add(CertificateDer::from(certificate.clone()))
            .map_err(|error| {
                TransportError::Other(format!("invalid trust certificate {index}: {error}"))
            })?;
    }
    Ok(roots)
}

pub(super) fn wrap_client_config(
    rustls_cfg: rustls::ClientConfig,
) -> Result<ClientConfig, TransportError> {
    let quic_cfg = QuicClientConfig::try_from(rustls_cfg)
        .map_err(|error| TransportError::Other(format!("quic client cfg: {error}")))?;
    let mut client_cfg = ClientConfig::new(Arc::new(quic_cfg));
    let mut transport = quinn::TransportConfig::default();
    transport.max_concurrent_uni_streams(64u32.into());
    transport.max_concurrent_bidi_streams(64u32.into());
    client_cfg.transport_config(Arc::new(transport));
    Ok(client_cfg)
}

fn finish_client_config(
    mut rustls_cfg: rustls::ClientConfig,
) -> Result<ClientConfig, TransportError> {
    rustls_cfg.alpn_protocols = vec![QUIC_ALPN_PROTOCOL.to_vec()];
    wrap_client_config(rustls_cfg)
}

/// Build the production client config. Verifies server certs against the
/// Mozilla WebPKI root store. Returns an error if the rustls builder
/// cannot resolve a default crypto provider.
pub(super) fn make_client_config() -> Result<ClientConfig, TransportError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    let rustls_cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| TransportError::Other(format!("rustls: {e}")))?
    .with_root_certificates(roots)
    .with_no_client_auth();

    tracing::info!(
        target: "acacia_net",
        "quic client config: verifier=webpki-roots (production)"
    );

    finish_client_config(rustls_cfg)
}

pub(super) fn make_rustls_client_config_with_trust(
    trust: &QuicClientTrust,
) -> Result<rustls::ClientConfig, TransportError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|error| TransportError::Other(format!("rustls: {error}")))?;

    let rustls_cfg = match &trust.roots {
        QuicTrustRoots::WebPki => {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            tracing::info!(
                target: "acacia_net",
                server_name = %trust.server_name,
                "quic client config: verifier=webpki-roots"
            );
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        QuicTrustRoots::Custom(certificates) => {
            let roots = root_store_from_der(certificates)?;
            tracing::info!(
                target: "acacia_net",
                server_name = %trust.server_name,
                roots = certificates.len(),
                "quic client config: verifier=custom-roots"
            );
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        QuicTrustRoots::PinnedCertificate(certificate) => {
            let roots = root_store_from_der(std::slice::from_ref(certificate))?;
            let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(
                Arc::new(roots),
                provider,
            )
            .build()
            .map_err(|error| TransportError::Other(format!("pinned verifier: {error}")))?;
            tracing::info!(
                target: "acacia_net",
                server_name = %trust.server_name,
                "quic client config: verifier=exact-certificate-pin"
            );
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(PinnedCertificateVerifier {
                    expected_certificate_der: certificate.clone(),
                    inner: verifier,
                }))
                .with_no_client_auth()
        }
    };

    Ok(rustls_cfg)
}

pub(super) fn make_client_config_with_trust(
    trust: &QuicClientTrust,
) -> Result<ClientConfig, TransportError> {
    finish_client_config(make_rustls_client_config_with_trust(trust)?)
}

/// Build a client config that trusts any server cert. **Insecure.** Gated
/// behind the `insecure-skip-verify` feature so production cdylibs never
/// link it.
#[cfg(any(test, feature = "insecure-skip-verify"))]
pub(super) fn make_client_config_insecure() -> Result<ClientConfig, TransportError> {
    let rustls_cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| TransportError::Other(format!("rustls: {e}")))?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(NoVerify::new()))
    .with_no_client_auth();

    tracing::warn!(
        target: "acacia_net",
        "quic client config: verifier=NoVerify (INSECURE; do not ship)"
    );

    finish_client_config(rustls_cfg)
}
