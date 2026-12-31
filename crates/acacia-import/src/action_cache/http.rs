use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use acacia_asset::{ImportActionIdentity, ImportManifest, ImportOutput, ImportRecord, ImportResult, Sha256Digest};
use sha2::{Digest, Sha256};
use ureq::http::header::{ACCEPT, ACCEPT_ENCODING, AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, IF_NONE_MATCH};
use ureq::http::{HeaderValue, Uri};
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{Connector, DefaultConnector};

use super::schema::{
    ActionDescriptor, DESCRIPTOR_SCHEMA, LocalObject, MAX_DESCRIPTOR_BYTES, MAX_OBJECT_BYTES, ObjectDescriptor,
    canonical_descriptor_bytes, local_objects, require_output_directory, validate_fetched_descriptor,
    validate_object_limit, validate_record_intrinsic,
};
use super::{ActionCacheError, ActionCacheTransport, CachedImport};

mod idle_timeout;
use idle_timeout::IdleTimeoutConnector;

const HTTP_SETUP_TIMEOUT: Duration = Duration::from_secs(10);
const HTTP_IDLE_TIMEOUT: Duration = Duration::from_secs(10);
// The idle-timeout connector keeps only deadlines within the idle timeout, so
// a longer setup budget would be cut short and reported as a body timeout.
const _: () = {
    assert!(HTTP_SETUP_TIMEOUT.as_nanos() <= HTTP_IDLE_TIMEOUT.as_nanos());
};
const IO_CHUNK_BYTES: usize = 64 * 1024;

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct HttpActionCacheCounters {
    hits: AtomicU64,
    misses: AtomicU64,
    stores: AtomicU64,
    bytes_downloaded: AtomicU64,
    bytes_uploaded: AtomicU64,
    fetch_ns: AtomicU64,
    store_ns: AtomicU64,
}

pub(crate) struct HttpActionCacheTransport {
    endpoint: String,
    authorization: Option<HeaderValue>,
    agent: ureq::Agent,
    counters: HttpActionCacheCounters,
}

impl HttpActionCacheTransport {
    pub(crate) fn new(endpoint: &str, bearer_token: Option<&str>) -> Result<Self, ActionCacheError> {
        let (endpoint, endpoint_is_https, endpoint_is_loopback) = normalize_endpoint(endpoint.to_string())?;
        if bearer_token.is_some() && !endpoint_is_https {
            return Err(ActionCacheError::AuthenticatedEndpointRequiresHttps);
        }
        if bearer_token.is_none() && !endpoint_is_https && !endpoint_is_loopback {
            return Err(ActionCacheError::AnonymousHttpEndpointRequiresLoopback);
        }
        let authorization = bearer_token.map(str::to_string).map(authorization_header).transpose()?;
        // No send-body or receive-body timeout: ureq would measure either over
        // the whole body. The idle-timeout connector bounds each wait instead.
        let config = ureq::Agent::config_builder()
            .timeout_resolve(Some(HTTP_SETUP_TIMEOUT))
            .timeout_connect(Some(HTTP_SETUP_TIMEOUT))
            .timeout_send_request(Some(HTTP_SETUP_TIMEOUT))
            .timeout_recv_response(Some(HTTP_SETUP_TIMEOUT))
            .max_redirects(0)
            .http_status_as_error(false)
            .build();
        let connector = DefaultConnector::new().chain(IdleTimeoutConnector(HTTP_IDLE_TIMEOUT));
        let agent = ureq::Agent::with_parts(config, connector, DefaultResolver::default());
        Ok(Self {
            endpoint,
            authorization,
            agent,
            counters: HttpActionCacheCounters::default(),
        })
    }

    fn action_url(&self, digest: &Sha256Digest) -> String {
        format!("{}/actions/sha256/{digest}", self.endpoint)
    }

    fn object_url(&self, digest: &Sha256Digest) -> String {
        format!("{}/objects/sha256/{digest}", self.endpoint)
    }

    fn get(
        &self,
        url: &str,
        accept: &'static str,
        operation: &'static str,
    ) -> Result<ureq::http::Response<ureq::Body>, ActionCacheError> {
        let mut request = self
            .agent
            .get(url)
            .header(ACCEPT, accept)
            .header(ACCEPT_ENCODING, "identity");
        if let Some(authorization) = &self.authorization {
            request = request.header(AUTHORIZATION, authorization.clone());
        }
        request
            .call()
            .map_err(|source| ActionCacheError::Http { operation, source })
    }

    fn put_bytes(
        &self,
        url: &str,
        content_type: &'static str,
        bytes: &[u8],
        operation: &'static str,
    ) -> Result<ureq::http::Response<ureq::Body>, ActionCacheError> {
        let mut request = self
            .agent
            .put(url)
            .header(CONTENT_TYPE, content_type)
            .header(IF_NONE_MATCH, "*")
            .header(ACCEPT_ENCODING, "identity");
        if let Some(authorization) = &self.authorization {
            request = request.header(AUTHORIZATION, authorization.clone());
        }
        request
            .send(bytes)
            .map_err(|source| ActionCacheError::Http { operation, source })
    }

    fn put_file(
        &self,
        url: &str,
        file: File,
        operation: &'static str,
    ) -> Result<ureq::http::Response<ureq::Body>, ActionCacheError> {
        let mut request = self
            .agent
            .put(url)
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(IF_NONE_MATCH, "*")
            .header(ACCEPT_ENCODING, "identity");
        if let Some(authorization) = &self.authorization {
            request = request.header(AUTHORIZATION, authorization.clone());
        }
        request
            .send(file)
            .map_err(|source| ActionCacheError::Http { operation, source })
    }

    fn fetch_descriptor_bytes(
        &self,
        action_digest: &Sha256Digest,
        allow_miss: bool,
    ) -> Result<Option<Vec<u8>>, ActionCacheError> {
        let mut response = self.get(&self.action_url(action_digest), "application/json", "action fetch")?;
        match response.status().as_u16() {
            200 => {
                validate_response_headers(&response, "action fetch", "application/json")?;
                read_descriptor_body(&mut response).map(Some)
            }
            404 if allow_miss => Ok(None),
            status => Err(ActionCacheError::UnexpectedStatus {
                operation: "action fetch",
                status,
            }),
        }
    }

    fn fetch_object_response(
        &self,
        object: &ObjectDescriptor,
    ) -> Result<ureq::http::Response<ureq::Body>, ActionCacheError> {
        validate_object_limit(object)?;
        let response = self.get(
            &self.object_url(&object.sha256),
            "application/octet-stream",
            "object fetch",
        )?;
        if response.status().as_u16() != 200 {
            return Err(ActionCacheError::UnexpectedStatus {
                operation: "object fetch",
                status: response.status().as_u16(),
            });
        }
        validate_response_headers(&response, "object fetch", "application/octet-stream")?;
        Ok(response)
    }

    fn fetch_object_to_temp(
        &self,
        object: &ObjectDescriptor,
        output_dir: &Path,
    ) -> Result<CacheTempFile, ActionCacheError> {
        let mut response = self.fetch_object_response(object)?;
        let (temp, mut file) = CacheTempFile::create(output_dir)?;
        stream_validated_object(&mut response, object, &mut file)?;
        drop(file);
        Ok(temp)
    }

    fn verify_remote_object(&self, object: &ObjectDescriptor) -> Result<(), ActionCacheError> {
        let mut response = self.fetch_object_response(object)?;
        stream_validated_object(&mut response, object, &mut std::io::sink())
    }

    fn upload_object(&self, object: &LocalObject) -> Result<u64, ActionCacheError> {
        let file = File::open(&object.path).map_err(|source| ActionCacheError::IO {
            operation: "open object for upload",
            source,
        })?;
        let response = self.put_file(&self.object_url(&object.descriptor.sha256), file, "object store")?;
        if response.status().is_success() {
            return Ok(object.descriptor.size_bytes);
        }
        if response.status().as_u16() == 412 {
            let existing = self.verify_remote_object(&object.descriptor);
            return match existing {
                Ok(()) => Ok(0),
                Err(ActionCacheError::ObjectSizeMismatch { .. })
                | Err(ActionCacheError::ObjectDigestMismatch { .. }) => {
                    Err(ActionCacheError::ImmutableContentMismatch { resource: "object" })
                }
                Err(error) => Err(error),
            };
        }
        Err(ActionCacheError::UnexpectedStatus {
            operation: "object store",
            status: response.status().as_u16(),
        })
    }

    fn upload_descriptor(&self, action_digest: &Sha256Digest, descriptor: &[u8]) -> Result<u64, ActionCacheError> {
        let response = self.put_bytes(
            &self.action_url(action_digest),
            "application/json",
            descriptor,
            "action store",
        )?;
        if response.status().is_success() {
            return Ok(descriptor.len() as u64);
        }
        if response.status().as_u16() == 412 {
            let existing = self
                .fetch_descriptor_bytes(action_digest, false)?
                .ok_or(ActionCacheError::ImmutableContentMismatch { resource: "action" })?;
            if existing == descriptor {
                return Ok(0);
            }
            return Err(ActionCacheError::ImmutableContentMismatch { resource: "action" });
        }
        Err(ActionCacheError::UnexpectedStatus {
            operation: "action store",
            status: response.status().as_u16(),
        })
    }
}

impl ActionCacheTransport for HttpActionCacheTransport {
    fn fetch(
        &self,
        action: &ImportActionIdentity,
        manifest: &ImportManifest,
        output_dir: &Path,
    ) -> Result<Option<CachedImport>, ActionCacheError> {
        let _span = tracing::info_span!(target: "acacia::import", "http_action_cache_fetch").entered();
        let started = Instant::now();
        let outcome = (|| {
            let action_digest = action.sha256();
            let Some(bytes) = self.fetch_descriptor_bytes(&action_digest, true)? else {
                self.counters.misses.fetch_add(1, Ordering::Relaxed);
                return Ok(None);
            };
            self.counters
                .bytes_downloaded
                .fetch_add(bytes.len() as u64, Ordering::Relaxed);
            let descriptor = validate_fetched_descriptor(&bytes, action, manifest)?;
            require_output_directory(output_dir)?;
            let mut objects = BTreeMap::new();
            for object in &descriptor.objects {
                let temp = self.fetch_object_to_temp(object, output_dir)?;
                self.counters
                    .bytes_downloaded
                    .fetch_add(object.size_bytes, Ordering::Relaxed);
                objects.insert(object.sha256.clone(), temp);
            }
            let result = materialize_result(&descriptor.record, &objects, output_dir)?;
            self.counters.hits.fetch_add(1, Ordering::Relaxed);
            Ok(Some(CachedImport {
                record: descriptor.record,
                result,
            }))
        })();
        self.counters
            .fetch_ns
            .fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
        outcome
    }

    fn store(&self, record: &ImportRecord, output_paths: &[PathBuf]) -> Result<(), ActionCacheError> {
        let _span = tracing::info_span!(target: "acacia::import", "http_action_cache_store").entered();
        let started = Instant::now();
        let outcome = (|| {
            validate_record_intrinsic(record)?;
            let objects = local_objects(record, output_paths)?;
            let descriptor = ActionDescriptor {
                schema: DESCRIPTOR_SCHEMA,
                record: record.clone(),
                objects: objects.values().map(|object| object.descriptor.clone()).collect(),
            };
            let bytes = canonical_descriptor_bytes(&descriptor)?;
            if bytes.len() as u64 > MAX_DESCRIPTOR_BYTES {
                return Err(ActionCacheError::DescriptorTooLarge {
                    limit_bytes: MAX_DESCRIPTOR_BYTES,
                });
            }
            let mut uploaded_bytes = 0u64;
            for object in objects.values() {
                uploaded_bytes = uploaded_bytes.saturating_add(self.upload_object(object)?);
            }
            uploaded_bytes = uploaded_bytes.saturating_add(self.upload_descriptor(&record.action.sha256(), &bytes)?);
            self.counters
                .bytes_uploaded
                .fetch_add(uploaded_bytes, Ordering::Relaxed);
            self.counters.stores.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })();
        self.counters
            .store_ns
            .fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
        outcome
    }

    fn stats(&self) -> super::ActionCacheStats {
        super::ActionCacheStats {
            hits: self.counters.hits.load(Ordering::Relaxed),
            misses: self.counters.misses.load(Ordering::Relaxed),
            stores: self.counters.stores.load(Ordering::Relaxed),
            bytes_downloaded: self.counters.bytes_downloaded.load(Ordering::Relaxed),
            bytes_uploaded: self.counters.bytes_uploaded.load(Ordering::Relaxed),
            fetch_ms: self.counters.fetch_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0,
            store_ms: self.counters.store_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0,
        }
    }
}

fn read_descriptor_body(response: &mut ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, ActionCacheError> {
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_DESCRIPTOR_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| ActionCacheError::IO {
            operation: "read action descriptor",
            source,
        })?;
    if bytes.len() as u64 > MAX_DESCRIPTOR_BYTES {
        return Err(ActionCacheError::DescriptorTooLarge {
            limit_bytes: MAX_DESCRIPTOR_BYTES,
        });
    }
    Ok(bytes)
}

pub(super) fn validate_response_headers(
    response: &ureq::http::Response<ureq::Body>,
    operation: &'static str,
    expected_content_type: &'static str,
) -> Result<(), ActionCacheError> {
    let actual_content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if actual_content_type != expected_content_type {
        return Err(ActionCacheError::UnexpectedContentType {
            operation,
            expected: expected_content_type,
            actual: actual_content_type.to_string(),
        });
    }
    if let Some(actual) = response
        .headers()
        .get(CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        && actual != "identity"
    {
        return Err(ActionCacheError::UnexpectedContentEncoding {
            operation,
            actual: actual.to_string(),
        });
    }
    Ok(())
}

fn stream_validated_object(
    response: &mut ureq::http::Response<ureq::Body>,
    object: &ObjectDescriptor,
    destination: &mut dyn Write,
) -> Result<(), ActionCacheError> {
    let mut reader = response.body_mut().as_reader();
    let mut hasher = Sha256::new();
    let mut total = 0_u64;
    let mut chunk = [0_u8; IO_CHUNK_BYTES];
    loop {
        let count = reader.read(&mut chunk).map_err(|source| ActionCacheError::IO {
            operation: "read cached object",
            source,
        })?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or_else(|| ActionCacheError::ObjectTooLarge {
                sha256: object.sha256.clone(),
                size_bytes: u64::MAX,
                limit_bytes: MAX_OBJECT_BYTES,
            })?;
        if total > object.size_bytes || total > MAX_OBJECT_BYTES {
            return Err(ActionCacheError::ObjectSizeMismatch {
                sha256: object.sha256.clone(),
                expected_bytes: object.size_bytes,
                actual_bytes: total,
            });
        }
        destination
            .write_all(&chunk[..count])
            .map_err(|source| ActionCacheError::IO {
                operation: "write cached object",
                source,
            })?;
        hasher.update(&chunk[..count]);
    }
    destination.flush().map_err(|source| ActionCacheError::IO {
        operation: "flush cached object",
        source,
    })?;
    if total != object.size_bytes {
        return Err(ActionCacheError::ObjectSizeMismatch {
            sha256: object.sha256.clone(),
            expected_bytes: object.size_bytes,
            actual_bytes: total,
        });
    }
    let actual = Sha256Digest::from_bytes(hasher.finalize().into());
    if actual != object.sha256 {
        return Err(ActionCacheError::ObjectDigestMismatch {
            expected: object.sha256.clone(),
            actual,
        });
    }
    Ok(())
}

fn materialize_result(
    record: &ImportRecord,
    objects: &BTreeMap<Sha256Digest, CacheTempFile>,
    output_dir: &Path,
) -> Result<ImportResult, ActionCacheError> {
    let mut created = Vec::new();
    let result = (|| {
        let mut outputs = Vec::with_capacity(record.outputs.len());
        for output in &record.outputs {
            let object = objects
                .get(&output.object_sha256)
                .ok_or(ActionCacheError::ObjectSetMismatch)?;
            let output_path = output_dir.join(format!("{}.acaciadata", output.asset_id));
            let (temp, mut destination) = CacheTempFile::create(output_dir)?;
            let mut source = File::open(object.path()).map_err(|source| ActionCacheError::IO {
                operation: "open downloaded object",
                source,
            })?;
            std::io::copy(&mut source, &mut destination).map_err(|source| ActionCacheError::IO {
                operation: "materialize cached output",
                source,
            })?;
            destination.flush().map_err(|source| ActionCacheError::IO {
                operation: "flush cached output",
                source,
            })?;
            drop(destination);
            temp.persist(&output_path)?;
            created.push(output_path.clone());
            outputs.push(ImportOutput {
                asset_id: output.asset_id,
                subasset: output.subasset.clone(),
                type_name: output.type_name.clone(),
                output_path: output_path.to_string_lossy().into_owned(),
                dependencies: output.dependencies.clone(),
                references: output.references.clone(),
            });
        }
        Ok(ImportResult { outputs })
    })();
    if result.is_err() {
        for path in created {
            let _ = std::fs::remove_file(path);
        }
    }
    result
}

fn normalize_endpoint(endpoint: String) -> Result<(String, bool, bool), ActionCacheError> {
    if endpoint.is_empty() || endpoint.trim() != endpoint {
        return Err(ActionCacheError::InvalidEndpoint);
    }
    let endpoint = endpoint.trim_end_matches('/').to_string();
    let uri = Uri::from_str(&endpoint).map_err(|_| ActionCacheError::InvalidEndpoint)?;
    if !matches!(uri.scheme_str(), Some("http") | Some("https"))
        || uri.authority().is_none()
        || uri
            .authority()
            .is_some_and(|authority| authority.as_str().contains('@'))
        || uri.query().is_some()
    {
        return Err(ActionCacheError::InvalidEndpoint);
    }
    let is_https = uri.scheme_str() == Some("https");
    let is_loopback = uri
        .host()
        .map(|host| {
            host.strip_prefix('[')
                .and_then(|host| host.strip_suffix(']'))
                .unwrap_or(host)
        })
        .and_then(|host| host.parse::<std::net::IpAddr>().ok())
        .is_some_and(|address| address.is_loopback());
    Ok((endpoint, is_https, is_loopback))
}

fn authorization_header(token: String) -> Result<HeaderValue, ActionCacheError> {
    if token.is_empty()
        || token.trim() != token
        || token
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return Err(ActionCacheError::InvalidBearerToken);
    }
    let mut value =
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| ActionCacheError::InvalidBearerToken)?;
    value.set_sensitive(true);
    Ok(value)
}

pub(super) struct CacheTempFile {
    path: Option<PathBuf>,
}

impl CacheTempFile {
    pub(super) fn create(directory: &Path) -> Result<(Self, File), ActionCacheError> {
        for _ in 0..64 {
            let sequence = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(".acacia-action-cache-{}-{sequence}.tmp", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    return Ok((Self { path: Some(path) }, file));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(source) => {
                    return Err(ActionCacheError::IO {
                        operation: "create cache temporary file",
                        source,
                    });
                }
            }
        }
        Err(ActionCacheError::IO {
            operation: "create cache temporary file",
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "could not allocate a unique cache temporary file",
            ),
        })
    }

    fn path(&self) -> &Path {
        self.path
            .as_deref()
            .expect("live cache temporary file must have a path")
    }

    fn persist(mut self, destination: &Path) -> Result<(), ActionCacheError> {
        if destination.exists() {
            return Err(ActionCacheError::IO {
                operation: "publish cached output",
                source: std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!("cached output {} already exists", destination.display()),
                ),
            });
        }
        let path = self.path.take().expect("live cache temporary file must have a path");
        if let Err(source) = std::fs::rename(&path, destination) {
            self.path = Some(path);
            return Err(ActionCacheError::IO {
                operation: "publish cached output",
                source,
            });
        }
        Ok(())
    }
}

impl Drop for CacheTempFile {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}
