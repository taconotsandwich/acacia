use std::fs;
use std::path::{Path, PathBuf};

use ffmpeg_next as ff;

use crate::audio::{AudioEncoder, AudioEncoderControls};
use crate::av1;
use crate::ebml;
use crate::spec::{FixtureSpec, Mutation};
use crate::video::{VideoEncoder, VideoEncoderControls};

/// Complete result of one profile-set generation attempt.
pub(super) struct GeneratedFixtures {
    /// Files that were encoded and can be described by the manifest.
    pub(super) fixtures: Vec<GeneratedFixture>,
    /// Honest omissions for capabilities the installed encoder cannot supply.
    pub(super) absent: Vec<AbsentFixture>,
}

/// A requested fixture intentionally omitted because its media property was unavailable.
pub(super) struct AbsentFixture {
    /// Requested specification, retained so the manifest can explain its purpose.
    pub(super) spec: FixtureSpec,
    /// Human-readable capability failure observed on this host.
    pub(super) reason: String,
}

/// Provenance learned while one fixture was encoded and mutated.
pub(super) struct GeneratedFixture {
    /// Declarative parameters from which the file was encoded.
    pub(super) spec: FixtureSpec,
    /// Completed fixture path used for hashing and property inspection.
    pub(super) path: PathBuf,
    /// Effective libsvtav1 settings used for this file.
    pub(super) video_controls: VideoEncoderControls,
    /// Effective libopus settings, absent when the fixture is silent.
    pub(super) audio_controls: Option<AudioEncoderControls>,
    /// Structural post-encode mutation, absent for valid files.
    pub(super) applied_mutation: Option<AppliedMutation>,
    /// Compressed rav1d planes, absent for intentional decode failures.
    pub(super) reference: Option<GeneratedReference>,
}

/// Stored rav1d output generated beside one decodable fixture.
pub(super) struct GeneratedReference {
    /// Path relative to the fixture output directory, for the manifest.
    pub(super) file: String,
    /// Completed reference path used for hashing.
    pub(super) path: PathBuf,
}

/// Exact byte ranges changed after a valid fixture was muxed.
pub(super) struct AppliedMutation {
    /// First byte removed or inverted.
    pub(super) byte_offset: usize,
    /// Complete Matroska block codec-payload range selected before mutation.
    #[cfg(test)]
    pub(super) packet_payload: std::ops::Range<usize>,
    /// Bytes removed or inverted inside that payload.
    #[cfg(test)]
    pub(super) affected_bytes: std::ops::Range<usize>,
    /// Complete file length before the mutation was applied.
    #[cfg(test)]
    pub(super) original_file_bytes: usize,
}

/// Encode every specification into `output` without sharing intermediate media.
pub(super) fn generate_all(
    output: &Path,
    specs: Vec<FixtureSpec>,
) -> Result<GeneratedFixtures, String> {
    fs::create_dir_all(output)
        .map_err(|error| format!("create fixture directory {}: {error}", output.display()))?;
    let mut fixtures = Vec::new();
    let mut absent = Vec::new();
    for spec in specs {
        match generate_one(output, spec.clone()) {
            Ok(fixture) => {
                if let Some(reason) = unavailable_dynamic_resize(&fixture)? {
                    remove_unavailable_fixture(&fixture.path)?;
                    absent.push(AbsentFixture { spec, reason });
                } else {
                    fixtures.push(fixture);
                }
            }
            Err(error)
                if spec.video.dynamic_resize.is_some() && is_resize_encoder_error(&error) =>
            {
                remove_unavailable_fixture(&output.join(spec.file))?;
                absent.push(AbsentFixture {
                    spec,
                    reason: format!(
                        "the installed libsvtav1 encoder could not produce a mid-stream resolution change: {error}"
                    ),
                });
            }
            Err(error)
                if spec.video.needs_display_geometry() && is_missing_padding_error(&error) =>
            {
                remove_unavailable_fixture(&output.join(spec.file))?;
                absent.push(AbsentFixture {
                    spec,
                    reason: format!(
                        "the installed libavformat muxer reserved no TrackEntry padding to hold WebM display geometry: {error}"
                    ),
                });
            }
            Err(error) => return Err(error),
        }
    }
    Ok(GeneratedFixtures { fixtures, absent })
}

fn generate_one(output_dir: &Path, spec: FixtureSpec) -> Result<GeneratedFixture, String> {
    let path = output_dir.join(spec.file);
    let mut output = ff::format::output_as(&path, "webm")
        .map_err(|error| format!("open {} for WebM output: {error}", path.display()))?;
    let global_header = output
        .format()
        .flags()
        .contains(ff::format::flag::Flags::GLOBAL_HEADER);
    let mut video = VideoEncoder::open(&mut output, &spec, global_header)?;
    let mut audio = spec
        .audio
        .map(|audio| AudioEncoder::open(&mut output, audio, global_header))
        .transpose()?;

    if spec.metadata_payload_bytes > 0 {
        let mut metadata = ff::Dictionary::new();
        metadata.set("comment", &"M".repeat(spec.metadata_payload_bytes));
        output.set_metadata(metadata);
    }
    let mut settings = ff::Dictionary::new();
    // Audio is encoded first. Disabling the forced interleave flush keeps its
    // packets queued until video arrives instead of writing one track in a run.
    settings.set("max_interleave_delta", "0");
    if spec.mutation == Some(Mutation::TruncateInsidePacket) {
        // Live WebM omits forward SeekHead/Cues references and uses unknown
        // enclosing sizes, so cutting a packet does not invalidate the header.
        settings.set("live", "1");
    }
    output
        .write_header_with(settings)
        .map_err(|error| format!("write {} header: {error}", path.display()))?;
    video.bind_output(&output);
    if let Some(audio) = audio.as_mut() {
        audio.bind_output(&output);
        audio.encode(&mut output)?;
    }
    video.encode(&mut output)?;
    let video_controls = video.controls();
    let audio_controls = audio.as_ref().map(AudioEncoder::controls);
    output
        .write_trailer()
        .map_err(|error| format!("write {} trailer: {error}", path.display()))?;
    drop(output);

    ebml::write_display_geometry(&path, &spec.video)?;

    let applied_mutation = spec
        .mutation
        .map(|mutation| apply_mutation(&path, mutation))
        .transpose()?;
    Ok(GeneratedFixture {
        spec,
        path,
        video_controls,
        audio_controls,
        applied_mutation,
        reference: None,
    })
}

fn apply_mutation(path: &Path, mutation: Mutation) -> Result<AppliedMutation, String> {
    let mut bytes =
        fs::read(path).map_err(|error| format!("read {} for mutation: {error}", path.display()))?;
    #[cfg(test)]
    let original_file_bytes = bytes.len();
    let packets = ebml::video_packet_payloads(&bytes)
        .map_err(|error| format!("locate packets in {}: {error}", path.display()))?;
    match mutation {
        Mutation::TruncateInsidePacket => {
            let packet = packets
                .iter()
                .rev()
                .find(|packet| packet.range.len() >= 8)
                .ok_or_else(|| {
                    format!(
                        "{} has no suitable video packet to truncate",
                        path.display()
                    )
                })?;
            let cut = packet.range.start + packet.range.len() / 2;
            bytes.truncate(cut);
            fs::write(path, bytes)
                .map_err(|error| format!("write truncated {}: {error}", path.display()))?;
            Ok(AppliedMutation {
                byte_offset: cut,
                #[cfg(test)]
                packet_payload: packet.range.clone(),
                #[cfg(test)]
                affected_bytes: cut..packet.range.end,
                #[cfg(test)]
                original_file_bytes,
            })
        }
        Mutation::DamagePacketPayload => {
            let damage = damage_range(&bytes, &packets).ok_or_else(|| {
                format!(
                    "{} has no suitable AV1 OBU payload to damage",
                    path.display()
                )
            })?;
            let start = damage.content.start;
            let end = start + damage.content.len().min(64);
            if start >= end {
                return Err(format!(
                    "AV1 OBU in {} is too small to damage",
                    path.display()
                ));
            }
            for byte in &mut bytes[start..end] {
                *byte ^= 0xff;
            }
            fs::write(path, bytes)
                .map_err(|error| format!("write damaged {}: {error}", path.display()))?;
            Ok(AppliedMutation {
                byte_offset: start,
                #[cfg(test)]
                packet_payload: damage.packet_payload,
                #[cfg(test)]
                affected_bytes: start..end,
                #[cfg(test)]
                original_file_bytes,
            })
        }
    }
}

struct DamageTarget {
    #[cfg(test)]
    packet_payload: std::ops::Range<usize>,
    content: std::ops::Range<usize>,
    key: bool,
}

fn damage_range(bytes: &[u8], packets: &[ebml::PacketPayload]) -> Option<DamageTarget> {
    let mut candidates = Vec::new();
    for packet in packets {
        let payload = bytes.get(packet.range.clone())?;
        let obus = av1::parse(payload).ok()?;
        for obu in obus
            .into_iter()
            .filter(|obu| obu.contains_coded_frame_data() && obu.payload.len() >= 32)
        {
            candidates.push(DamageTarget {
                #[cfg(test)]
                packet_payload: packet.range.clone(),
                content: packet.range.start + obu.payload.start
                    ..packet.range.start + obu.payload.end,
                key: packet.key,
            });
        }
    }
    candidates
        .into_iter()
        .max_by_key(|candidate| (candidate.key, candidate.content.len()))
}

fn unavailable_dynamic_resize(fixture: &GeneratedFixture) -> Result<Option<String>, String> {
    let Some(resize) = fixture.spec.video.dynamic_resize else {
        return Ok(None);
    };
    let expected = fixture
        .spec
        .video
        .frames
        .iter()
        .enumerate()
        .map(|(index, _)| {
            if index < resize.event_frame {
                (fixture.spec.video.width, fixture.spec.video.height)
            } else {
                (
                    fixture.spec.video.width * 8 / u32::from(resize.denominator),
                    fixture.spec.video.height * 8 / u32::from(resize.denominator),
                )
            }
        })
        .collect::<Vec<_>>();
    match crate::video::decoded_dimensions(&fixture.path) {
        Ok(actual) if actual == expected => Ok(None),
        Ok(actual) => Ok(Some(format!(
            "the installed libsvtav1 encoder accepted resize controls but decoded dimensions were {actual:?}, not {expected:?}"
        ))),
        Err(error) => Ok(Some(format!(
            "the installed libsvtav1 encoder did not produce a decodable mid-stream resolution change: {error}"
        ))),
    }
}

fn is_resize_encoder_error(error: &str) -> bool {
    [
        "open libsvtav1 encoder",
        "send AV1 frame",
        "finish AV1 encoder",
        "receive AV1 packet",
    ]
    .iter()
    .any(|prefix| error.starts_with(prefix))
}

/// Whether the geometry writer found no reserved padding to overwrite.
///
/// FFmpeg 9 reserves a Void inside TrackEntry that the writer replaces in
/// place, which is what keeps every later byte offset stable. Older muxers
/// reserve nothing, so a fixture whose geometry is not the WebM default
/// cannot be produced on that host at all.
fn is_missing_padding_error(error: &str) -> bool {
    error.ends_with(ebml::NO_RESERVED_PADDING)
}

fn remove_unavailable_fixture(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "remove unavailable fixture {}: {error}",
            path.display()
        )),
    }
}
