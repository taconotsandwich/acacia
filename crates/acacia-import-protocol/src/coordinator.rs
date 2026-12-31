use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::Arc;

use acacia_asset::{
    AssetKey, ImportAnalyzeRequest, ImportExecuteRequest, ImportTarget, ImportValidateSettingsRequest, ImporterRequest,
    ImporterSettings,
};
use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::framing::{read_json_frame, write_json_frame};
use crate::{CoordinatorFrame, FrameError, ImporterInvocation, WorkerInitialization};

/// The coordinator's end of a session with one worker, after the session
/// token.
///
/// Every analysis request of a pass shares one map of asset ids by key, which
/// names the whole project. The writer sends it once, before the first request
/// that carries it, and again only when a request carries a different one. A
/// worker that replaces another has a writer of its own, so it is sent the map
/// too.
pub struct CoordinatorFrameWriter<W> {
    writer: W,
    asset_ids_by_key: Option<Arc<BTreeMap<AssetKey, AssetId>>>,
}

impl<W: Write> CoordinatorFrameWriter<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            asset_ids_by_key: None,
        }
    }

    /// The pipe itself, for the session token that precedes the frames.
    pub fn get_mut(&mut self) -> &mut W {
        &mut self.writer
    }

    pub fn write_frame(&mut self, frame: &CoordinatorFrame) -> Result<(), FrameError> {
        if let CoordinatorFrame::Invoke(invocation) = frame
            && let ImporterRequest::Analyze(request) = invocation.request()
        {
            let asset_ids_by_key = request.asset_ids_by_key();
            // Equal pointers compare without a look at the entries, so only
            // the first request of a pass pays for the comparison.
            if self.asset_ids_by_key.as_ref() != Some(asset_ids_by_key) {
                write_json_frame(
                    &mut self.writer,
                    &CoordinatorMessage::AssetIdsByKey(Cow::Borrowed(asset_ids_by_key)),
                )?;
            }
            self.asset_ids_by_key = Some(Arc::clone(asset_ids_by_key));
        }
        write_json_frame(&mut self.writer, &CoordinatorMessage::from(frame))
    }
}

/// The worker's end of its session, after the session token. It gives each
/// analysis request the asset ids by key the coordinator sent last.
pub struct CoordinatorFrameReader<R> {
    reader: R,
    asset_ids_by_key: Option<Arc<BTreeMap<AssetKey, AssetId>>>,
}

impl<R: Read> CoordinatorFrameReader<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            asset_ids_by_key: None,
        }
    }

    pub fn read_frame(&mut self) -> Result<CoordinatorFrame, FrameError> {
        loop {
            let frame = match read_json_frame(&mut self.reader)? {
                CoordinatorMessage::AssetIdsByKey(asset_ids_by_key) => {
                    self.asset_ids_by_key = Some(Arc::new(asset_ids_by_key.into_owned()));
                    continue;
                }
                CoordinatorMessage::Initialize(initialization) => {
                    CoordinatorFrame::Initialize(Box::new(initialization.into_owned()))
                }
                CoordinatorMessage::Invoke(invocation) => {
                    CoordinatorFrame::Invoke(Box::new(self.invocation(invocation)?))
                }
                CoordinatorMessage::Cancel { request_id } => CoordinatorFrame::Cancel { request_id },
                CoordinatorMessage::Shutdown => CoordinatorFrame::Shutdown,
            };
            return Ok(frame);
        }
    }

    fn invocation(&self, message: InvocationMessage<'_>) -> Result<ImporterInvocation, FrameError> {
        let request = match message.request {
            RequestMessage::ValidateSettings(request) => ImporterRequest::ValidateSettings(request.into_owned()),
            RequestMessage::Analyze(request) => {
                let asset_ids_by_key = self
                    .asset_ids_by_key
                    .as_ref()
                    .ok_or_else(|| invalid("an analysis request arrived before the asset ids by key"))?;
                ImporterRequest::Analyze(
                    ImportAnalyzeRequest::new(
                        request.asset_id,
                        request.source_key.into_owned(),
                        request.source_path,
                        request.asset_root,
                        request.settings.into_owned(),
                        request.target.into_owned(),
                        Arc::clone(asset_ids_by_key),
                    )
                    .map_err(invalid)?,
                )
            }
            RequestMessage::Execute(request) => ImporterRequest::Execute(request.into_owned()),
        };
        ImporterInvocation::new(message.request_id, message.importer_id, request).map_err(invalid)
    }
}

fn invalid(error: impl std::fmt::Display) -> FrameError {
    FrameError::Decode(serde::de::Error::custom(error))
}

/// What crosses the pipe for a [`CoordinatorFrame`]. It borrows what it is
/// written from.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[expect(
    clippy::large_enum_variant,
    reason = "one message lives at a time, while its frame is written or read"
)]
enum CoordinatorMessage<'a> {
    Initialize(Cow<'a, WorkerInitialization>),
    AssetIdsByKey(Cow<'a, BTreeMap<AssetKey, AssetId>>),
    Invoke(InvocationMessage<'a>),
    Cancel { request_id: u64 },
    Shutdown,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct InvocationMessage<'a> {
    request_id: u64,
    importer_id: Cow<'a, str>,
    request: RequestMessage<'a>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", content = "request", rename_all = "snake_case", deny_unknown_fields)]
#[expect(
    clippy::large_enum_variant,
    reason = "one message lives at a time, while its frame is written or read"
)]
enum RequestMessage<'a> {
    ValidateSettings(Cow<'a, ImportValidateSettingsRequest>),
    Analyze(AnalyzeMessage<'a>),
    Execute(Cow<'a, ImportExecuteRequest>),
}

/// An analysis request without its asset ids by key, which are the last ones
/// sent.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AnalyzeMessage<'a> {
    asset_id: AssetId,
    source_key: Cow<'a, AssetKey>,
    source_path: Cow<'a, str>,
    asset_root: Cow<'a, str>,
    settings: Cow<'a, ImporterSettings>,
    target: Cow<'a, ImportTarget>,
}

impl<'a> From<&'a CoordinatorFrame> for CoordinatorMessage<'a> {
    fn from(frame: &'a CoordinatorFrame) -> Self {
        match frame {
            CoordinatorFrame::Initialize(initialization) => Self::Initialize(Cow::Borrowed(initialization)),
            CoordinatorFrame::Invoke(invocation) => Self::Invoke(InvocationMessage {
                request_id: invocation.request_id(),
                importer_id: Cow::Borrowed(invocation.importer_id()),
                request: RequestMessage::from(invocation.request()),
            }),
            CoordinatorFrame::Cancel { request_id } => Self::Cancel {
                request_id: *request_id,
            },
            CoordinatorFrame::Shutdown => Self::Shutdown,
        }
    }
}

impl<'a> From<&'a ImporterRequest> for RequestMessage<'a> {
    fn from(request: &'a ImporterRequest) -> Self {
        match request {
            ImporterRequest::ValidateSettings(request) => Self::ValidateSettings(Cow::Borrowed(request)),
            ImporterRequest::Analyze(request) => Self::Analyze(AnalyzeMessage {
                asset_id: request.asset_id(),
                source_key: Cow::Borrowed(request.source_key()),
                source_path: Cow::Borrowed(request.source_path()),
                asset_root: Cow::Borrowed(request.asset_root()),
                settings: Cow::Borrowed(request.settings()),
                target: Cow::Borrowed(request.target()),
            }),
            ImporterRequest::Execute(request) => Self::Execute(Cow::Borrowed(request)),
        }
    }
}

#[cfg(test)]
#[path = "tests/coordinator/mod.rs"]
mod tests;
