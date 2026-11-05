use acacia_editor::host::EditorHost;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

use crate::{ScenarioScope, scenario::read_bounded_regular_file};

use super::{
    fixture::WORLD_PATH,
    projection::{
        ProtocolProjection, SessionProjection, capture_session, expected_protocol_edited,
        expected_protocol_initial, initial_projection, protocol_projection, qualify_project_root,
    },
    protocol,
};

const MAX_WORLD_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
pub(super) struct ParityState {
    setup: Vec<String>,
    direct_initial_session: Result<SessionProjection, String>,
    direct_initial: Result<ProtocolProjection, String>,
    ndjson_initial: Result<ProtocolProjection, String>,
    sequence_ready: bool,
    result: Option<ParityResult>,
}

#[derive(Debug)]
struct ParityResult {
    direct_responses: Vec<EditorHostResponse>,
    direct_projection: Result<ProtocolProjection, String>,
    ndjson_responses: Result<Vec<EditorHostResponse>, String>,
    ndjson_projection: Result<ProtocolProjection, String>,
    finish: Result<(), String>,
}

impl ParityState {
    pub(super) fn prepare(scope: &mut ScenarioScope) -> Result<Self, String> {
        let (setup, direct_initial_session, direct_initial) = {
            let adapter = scope.editor_session()?;
            adapter.validate_import_worker()?;
            let root = adapter.installation().filesystem_root().to_owned();
            let mut session = adapter.session_mut()?;
            let setup = qualify_project_root(&session, &root)
                .err()
                .into_iter()
                .collect();
            let direct_initial_session = capture_session(&session);
            let host = EditorHost::new();
            let response = host.dispatch(&mut session, protocol::snapshot_request());
            (
                setup,
                direct_initial_session,
                protocol_projection(&response),
            )
        };
        scope.editor_ndjson_process()?.validate_executables()?;
        let ndjson_initial =
            capture_ndjson_projection(scope.request_editor_ndjson(&protocol::snapshot_request()));
        Ok(Self {
            setup,
            direct_initial_session,
            direct_initial,
            ndjson_initial,
            sequence_ready: false,
            result: None,
        })
    }

    pub(super) fn prepare_sequence(&mut self) -> Result<(), String> {
        if self.sequence_ready {
            return Err(
                "reviewed editor request sequence Given executed more than once".to_owned(),
            );
        }
        self.sequence_ready = true;
        Ok(())
    }

    pub(super) fn execute(&mut self, scope: &mut ScenarioScope) -> Result<(), String> {
        if !self.sequence_ready {
            return Err("reviewed editor parity When ran before request-sequence Given".to_owned());
        }
        if self.result.is_some() {
            return Err("reviewed editor parity When executed more than once".to_owned());
        }
        let requests = protocol::reviewed_sequence();
        let (direct_responses, direct_projection) = {
            let adapter = scope.editor_session()?;
            let mut session = adapter.session_mut()?;
            let host = EditorHost::new();
            let responses = requests
                .iter()
                .cloned()
                .map(|request| host.dispatch(&mut session, request))
                .collect();
            let snapshot = host.dispatch(&mut session, protocol::snapshot_request());
            (responses, protocol_projection(&snapshot))
        };
        let ndjson_responses = request_sequence(scope, &requests);
        let ndjson_projection =
            capture_ndjson_projection(scope.request_editor_ndjson(&protocol::snapshot_request()));
        let finish = scope.finish_editor_ndjson_process();
        self.result = Some(ParityResult {
            direct_responses,
            direct_projection,
            ndjson_responses,
            ndjson_projection,
            finish,
        });
        Ok(())
    }

    pub(super) fn qualify_direct_responses(&self) -> Result<(), String> {
        self.qualify_initial()?;
        let result = self.result()?;
        let expected = protocol::expected_sequence_responses();
        if result.direct_responses == expected {
            Ok(())
        } else {
            Err(format!(
                "direct editor responses {:?} differ from reviewed {:?}",
                result.direct_responses, expected
            ))
        }
    }

    pub(super) fn qualify_ndjson_responses(&self) -> Result<(), String> {
        self.qualify_initial()?;
        let result = self.result()?;
        result
            .finish
            .as_ref()
            .map_err(|error| format!("finish editor NDJSON process: {error}"))?;
        let responses = result
            .ndjson_responses
            .as_ref()
            .map_err(|error| format!("run editor NDJSON sequence: {error}"))?;
        let expected = protocol::expected_sequence_responses();
        if *responses == expected {
            Ok(())
        } else {
            Err(format!(
                "NDJSON editor responses {responses:?} differ from reviewed {expected:?}"
            ))
        }
    }

    pub(super) fn qualify_direct_projection(&self) -> Result<(), String> {
        self.qualify_initial()?;
        expect_protocol_projection(
            &self.result()?.direct_projection,
            &expected_protocol_edited(),
            "direct final",
        )
    }

    pub(super) fn qualify_ndjson_projection(&self) -> Result<(), String> {
        self.qualify_initial()?;
        let result = self.result()?;
        result
            .finish
            .as_ref()
            .map_err(|error| format!("finish editor NDJSON process: {error}"))?;
        expect_protocol_projection(
            &result.ndjson_projection,
            &expected_protocol_edited(),
            "NDJSON final",
        )
    }

    pub(super) fn qualify_route_parity(&self) -> Result<(), String> {
        let result = self.result()?;
        let ndjson_responses = result
            .ndjson_responses
            .as_ref()
            .map_err(|error| format!("run editor NDJSON sequence: {error}"))?;
        let direct_projection = result
            .direct_projection
            .as_ref()
            .map_err(|error| format!("capture direct final projection: {error}"))?;
        let ndjson_projection = result
            .ndjson_projection
            .as_ref()
            .map_err(|error| format!("capture NDJSON final projection: {error}"))?;
        if result.direct_responses != *ndjson_responses {
            return Err(format!(
                "direct responses {:?} differ from NDJSON responses {ndjson_responses:?}",
                result.direct_responses
            ));
        }
        if direct_projection != ndjson_projection {
            return Err(format!(
                "direct final projection {direct_projection:?} differs from NDJSON \
                 {ndjson_projection:?}"
            ));
        }
        Ok(())
    }

    fn qualify_initial(&self) -> Result<(), String> {
        if !self.setup.is_empty() {
            return Err(self.setup.join("; "));
        }
        expect_session_projection(
            &self.direct_initial_session,
            &initial_projection(),
            "direct initial session",
        )?;
        let expected = expected_protocol_initial();
        expect_protocol_projection(&self.direct_initial, &expected, "direct initial")?;
        expect_protocol_projection(&self.ndjson_initial, &expected, "NDJSON initial")
    }

    fn result(&self) -> Result<&ParityResult, String> {
        self.result
            .as_ref()
            .ok_or_else(|| "reviewed editor parity Then ran before When".to_owned())
    }
}

#[derive(Debug)]
pub(super) struct MalformedState {
    ndjson_root: std::path::PathBuf,
    setup: Vec<String>,
    direct_initial: Result<SessionProjection, String>,
    before: Result<ProtocolProjection, String>,
    disk_before: Result<Vec<u8>, String>,
    result: Option<MalformedResult>,
}

#[derive(Debug)]
struct MalformedResult {
    response: Result<EditorHostResponse, String>,
    after: Result<ProtocolProjection, String>,
    disk_after: Result<Vec<u8>, String>,
    finish: Result<(), String>,
}

impl MalformedState {
    pub(super) fn prepare(scope: &mut ScenarioScope) -> Result<Self, String> {
        let (setup, direct_initial) = {
            let adapter = scope.editor_session()?;
            let root = adapter.installation().filesystem_root().to_owned();
            let session = adapter.session()?;
            (
                qualify_project_root(&session, &root)
                    .err()
                    .into_iter()
                    .collect(),
                capture_session(&session),
            )
        };
        let ndjson_root = scope.editor_ndjson_process()?.filesystem_root().to_owned();
        let disk_before = read_world(&ndjson_root);
        let before =
            capture_ndjson_projection(scope.request_editor_ndjson(&protocol::snapshot_request()));
        Ok(Self {
            ndjson_root,
            setup,
            direct_initial,
            before,
            disk_before,
            result: None,
        })
    }

    pub(super) fn execute(&mut self, scope: &mut ScenarioScope) -> Result<(), String> {
        if self.result.is_some() {
            return Err("reviewed malformed editor When executed more than once".to_owned());
        }
        let response = scope.request_editor_ndjson(&protocol::malformed_rename_request());
        let after =
            capture_ndjson_projection(scope.request_editor_ndjson(&protocol::snapshot_request()));
        let disk_after = read_world(&self.ndjson_root);
        let finish = scope.finish_editor_ndjson_process();
        self.result = Some(MalformedResult {
            response,
            after,
            disk_after,
            finish,
        });
        Ok(())
    }

    pub(super) fn qualify_response(&self) -> Result<(), String> {
        let result = self.result()?;
        let response = result
            .response
            .as_ref()
            .map_err(|error| format!("send malformed editor request: {error}"))?;
        let expected = protocol::expected_malformed_response();
        if *response == expected {
            Ok(())
        } else {
            Err(format!(
                "malformed editor response {response:?} differs from reviewed {expected:?}"
            ))
        }
    }

    pub(super) fn qualify_unchanged(&self) -> Result<(), String> {
        if !self.setup.is_empty() {
            return Err(self.setup.join("; "));
        }
        expect_session_projection(
            &self.direct_initial,
            &initial_projection(),
            "direct initial session",
        )?;
        let expected = expected_protocol_initial();
        expect_protocol_projection(&self.before, &expected, "recorded pre-request")?;
        let result = self.result()?;
        result
            .finish
            .as_ref()
            .map_err(|error| format!("finish editor NDJSON process: {error}"))?;
        let before = self
            .before
            .as_ref()
            .map_err(|error| format!("capture pre-request editor projection: {error}"))?;
        let after = result
            .after
            .as_ref()
            .map_err(|error| format!("capture post-request editor projection: {error}"))?;
        if before != after {
            return Err(format!(
                "malformed request changed editor projection from {before:?} to {after:?}"
            ));
        }
        let disk_before = self
            .disk_before
            .as_ref()
            .map_err(|error| format!("read pre-request editor world: {error}"))?;
        let disk_after = result
            .disk_after
            .as_ref()
            .map_err(|error| format!("read post-request editor world: {error}"))?;
        if disk_before != disk_after {
            return Err(format!(
                "malformed request changed editor world bytes from {} to {}",
                acacia_asset::hash_bytes(disk_before),
                acacia_asset::hash_bytes(disk_after)
            ));
        }
        Ok(())
    }

    fn result(&self) -> Result<&MalformedResult, String> {
        self.result
            .as_ref()
            .ok_or_else(|| "reviewed malformed editor Then ran before When".to_owned())
    }
}

fn request_sequence(
    scope: &mut ScenarioScope,
    requests: &[EditorHostRequest],
) -> Result<Vec<EditorHostResponse>, String> {
    requests
        .iter()
        .map(|request| scope.request_editor_ndjson(request))
        .collect()
}

fn capture_ndjson_projection(
    response: Result<EditorHostResponse, String>,
) -> Result<ProtocolProjection, String> {
    response.and_then(|response| protocol_projection(&response))
}

fn expect_protocol_projection(
    observed: &Result<ProtocolProjection, String>,
    expected: &ProtocolProjection,
    label: &str,
) -> Result<(), String> {
    match observed {
        Ok(observed) if observed == expected => Ok(()),
        Ok(observed) => Err(format!(
            "{label} editor projection {observed:?} differs from {expected:?}"
        )),
        Err(error) => Err(format!("capture {label} editor projection: {error}")),
    }
}

fn expect_session_projection(
    observed: &Result<SessionProjection, String>,
    expected: &SessionProjection,
    label: &str,
) -> Result<(), String> {
    match observed {
        Ok(observed) if observed == expected => Ok(()),
        Ok(observed) => Err(format!(
            "{label} editor projection {observed:?} differs from {expected:?}"
        )),
        Err(error) => Err(format!("capture {label} editor projection: {error}")),
    }
}

fn read_world(root: &std::path::Path) -> Result<Vec<u8>, String> {
    read_bounded_regular_file(
        &root.join(WORLD_PATH),
        MAX_WORLD_BYTES,
        "reviewed editor NDJSON world",
    )
}
