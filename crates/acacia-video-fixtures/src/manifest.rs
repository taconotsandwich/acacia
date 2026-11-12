use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use acacia_video_fixtures::conformance::{RAV1D_BACKEND_NAME, REFERENCE_COMPRESSION};
use ffmpeg_next as ff;
use serde_json::Value;

use crate::author::{AbsentAuthorFixture, GeneratedAuthorFixture, GeneratedAuthorMedia};
use crate::generate::{AbsentFixture, GeneratedFixture, GeneratedFixtures};
use crate::sha256;
use crate::spec::{AuthorMediaKind, FixtureSpec, large_specs};

mod preserve;

use preserve::{PreservedEntries, write_entry as write_preserved_entry};

/// Name shared by checked-in and on-demand manifest files.
pub(super) const MANIFEST_FILE: &str = "manifest.json";
/// The `schema` every manifest is written with and the only one it is read at.
const MANIFEST_SCHEMA: u64 = 1;

/// Which intentionally separate fixture collection a manifest describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProfileSet {
    /// Media committed for runtime and hardware-conformance tests.
    CheckedIn,
    /// Large allocation profiles generated only into an explicit target.
    Large,
}

/// Write hashes and generation parameters beside the files they describe.
pub(super) fn write_manifest(
    output: &Path,
    generated: &GeneratedFixtures,
    author_media: &GeneratedAuthorMedia,
    profile_set: ProfileSet,
) -> Result<(), String> {
    let preserved = PreservedEntries::load(output, generated, author_media)?;
    let codec_version = version_string(ff::codec::version());
    let format_version = version_string(ff::format::version());
    let mut json = String::new();
    writeln!(json, "{{").expect("write to String");
    writeln!(json, "  \"schema\": {MANIFEST_SCHEMA},").expect("write to String");
    writeln!(
        json,
        "  \"profile_set\": {},",
        quoted(match profile_set {
            ProfileSet::CheckedIn => "checked-in runtime and hardware matrix",
            ProfileSet::Large => "on-demand large resolutions",
        })
    )
    .expect("write to String");
    writeln!(
        json,
        "  \"generator\": {},",
        quoted(concat!("acacia-video-fixtures ", env!("CARGO_PKG_VERSION")))
    )
    .expect("write to String");
    writeln!(json, "  \"fixtures\": [").expect("write to String");
    let runtime_count = generated.fixtures.len() + preserved.fixtures.len();
    for (index, fixture) in generated.fixtures.iter().enumerate() {
        write_fixture(&mut json, fixture, &codec_version, &format_version)?;
        writeln!(
            json,
            "    }}{}",
            if index + 1 == runtime_count { "" } else { "," }
        )
        .expect("write to String");
    }
    for (offset, fixture) in preserved.fixtures.iter().enumerate() {
        write_preserved_entry(
            &mut json,
            fixture,
            generated.fixtures.len() + offset + 1 < runtime_count,
        )?;
    }
    writeln!(json, "  ],").expect("write to String");
    write_author_media(
        &mut json,
        &author_media.fixtures,
        &preserved.author_media,
        &codec_version,
        &format_version,
    )?;
    write_on_demand(&mut json, profile_set)?;
    write_absent(&mut json, &generated.absent, &author_media.absent);
    writeln!(json, "}}").expect("write to String");
    fs::write(output.join(MANIFEST_FILE), json)
        .map_err(|error| format!("write fixture manifest: {error}"))
}

fn write_author_media(
    json: &mut String,
    fixtures: &[GeneratedAuthorFixture],
    preserved: &[Value],
    codec_version: &str,
    format_version: &str,
) -> Result<(), String> {
    writeln!(json, "  \"author_media\": [").expect("write to String");
    let total = fixtures.len() + preserved.len();
    for (index, fixture) in fixtures.iter().enumerate() {
        write_author_fixture(json, fixture, codec_version, format_version)?;
        writeln!(json, "    }}{}", if index + 1 == total { "" } else { "," })
            .expect("write to String");
    }
    for (offset, fixture) in preserved.iter().enumerate() {
        write_preserved_entry(json, fixture, fixtures.len() + offset + 1 < total)?;
    }
    writeln!(json, "  ],").expect("write to String");
    Ok(())
}

fn write_author_fixture(
    json: &mut String,
    fixture: &GeneratedAuthorFixture,
    codec_version: &str,
    format_version: &str,
) -> Result<(), String> {
    let spec = &fixture.spec;
    writeln!(json, "    {{").expect("write to String");
    writeln!(json, "      \"file\": {},", quoted(spec.file)).expect("write to String");
    writeln!(
        json,
        "      \"sha256\": {},",
        quoted(&sha256(&fixture.path)?)
    )
    .expect("write to String");
    writeln!(json, "      \"purpose\": {},", quoted(spec.purpose)).expect("write to String");
    writeln!(
        json,
        "      \"disposition\": {},",
        quoted(&spec.disposition.to_string())
    )
    .expect("write to String");
    writeln!(json, "      \"libraries\": {{").expect("write to String");
    writeln!(json, "        \"libavcodec\": {},", quoted(codec_version)).expect("write to String");
    writeln!(json, "        \"libavformat\": {},", quoted(format_version))
        .expect("write to String");
    writeln!(
        json,
        "        \"ffmpeg_executable\": {}",
        quoted(&fixture.ffmpeg_version)
    )
    .expect("write to String");
    writeln!(json, "      }},").expect("write to String");
    writeln!(json, "      \"parameters\": {{").expect("write to String");
    writeln!(
        json,
        "        \"file_extension\": {},",
        quoted(
            Path::new(spec.file)
                .extension()
                .and_then(|extension| extension.to_str())
                .expect("author fixture names have UTF-8 extensions")
        )
    )
    .expect("write to String");
    writeln!(
        json,
        "        \"container\": {},",
        quoted(spec.kind.container())
    )
    .expect("write to String");
    write_optional_string(json, "video_codec", spec.kind.video_codec(), true);
    write_optional_string(json, "audio_codec", spec.kind.audio_codec(), true);
    write_optional_string(
        json,
        "av1_profile",
        (spec.kind == AuthorMediaKind::TenBitAv1WebM).then_some("Main; 10-bit; 4:2:0"),
        true,
    );
    write_optional_string(json, "engine_refusal", spec.engine_refusal, true);
    writeln!(
        json,
        "        \"encoders\": {},",
        string_array(spec.ffmpeg_requirements.encoders)
    )
    .expect("write to String");
    writeln!(
        json,
        "        \"ffmpeg_arguments\": {}",
        string_array(&fixture.arguments)
    )
    .expect("write to String");
    writeln!(json, "      }}").expect("write to String");
    Ok(())
}

fn write_fixture(
    json: &mut String,
    fixture: &GeneratedFixture,
    codec_version: &str,
    format_version: &str,
) -> Result<(), String> {
    let spec = &fixture.spec;
    writeln!(json, "    {{").expect("write to String");
    writeln!(json, "      \"file\": {},", quoted(spec.file)).expect("write to String");
    writeln!(
        json,
        "      \"sha256\": {},",
        quoted(&sha256(&fixture.path)?)
    )
    .expect("write to String");
    write_reference(json, fixture)?;
    writeln!(json, "      \"purpose\": {},", quoted(spec.purpose)).expect("write to String");
    writeln!(json, "      \"libraries\": {{").expect("write to String");
    writeln!(json, "        \"libavcodec\": {},", quoted(codec_version)).expect("write to String");
    writeln!(json, "        \"libavformat\": {}", quoted(format_version)).expect("write to String");
    writeln!(json, "      }},").expect("write to String");
    writeln!(json, "      \"parameters\": {{").expect("write to String");
    writeln!(json, "        \"container\": \"WebM\",").expect("write to String");
    writeln!(
        json,
        "        \"container_live_mode\": {},",
        spec.container_live_mode
    )
    .expect("write to String");
    writeln!(json, "        \"video_codec\": \"AV1\",").expect("write to String");
    writeln!(
        json,
        "        \"video_encoder\": {},",
        quoted(fixture.video_controls.encoder)
    )
    .expect("write to String");
    writeln!(json, "        \"video_encoder_controls\": {{").expect("write to String");
    writeln!(
        json,
        "          \"preset\": {},",
        fixture.video_controls.preset
    )
    .expect("write to String");
    writeln!(json, "          \"crf\": {},", fixture.video_controls.crf).expect("write to String");
    writeln!(
        json,
        "          \"svtav1_params\": {}",
        quoted(&fixture.video_controls.svtav1_params)
    )
    .expect("write to String");
    writeln!(json, "        }},").expect("write to String");
    writeln!(
        json,
        "        \"coded_dimensions\": [{}, {}],",
        spec.video.width, spec.video.height
    )
    .expect("write to String");
    writeln!(
        json,
        "        \"frame_count\": {},",
        spec.video.frames.len()
    )
    .expect("write to String");
    write_timings(json, spec);
    writeln!(json, "        \"gop_frames\": {},", spec.video.gop).expect("write to String");
    writeln!(
        json,
        "        \"reordering\": {},",
        quoted(&spec.video.prediction.to_string())
    )
    .expect("write to String");
    write_optional_number(
        json,
        "rotation_degrees_clockwise",
        spec.video.rotation_degrees_clockwise.map(u64::from),
        true,
    );
    writeln!(
        json,
        "        \"pixel_aspect_ratio\": {},",
        quoted(&format!(
            "{}:{}",
            spec.video.pixel_aspect_ratio.0, spec.video.pixel_aspect_ratio.1
        ))
    )
    .expect("write to String");
    writeln!(
        json,
        "        \"color_range\": {},",
        quoted(&spec.video.range.to_string())
    )
    .expect("write to String");
    writeln!(
        json,
        "        \"color_primaries\": {},",
        quoted(&spec.video.primaries.to_string())
    )
    .expect("write to String");
    writeln!(
        json,
        "        \"bit_depth\": {},",
        spec.video.bit_depth.bits()
    )
    .expect("write to String");
    write_dynamic_resize(json, spec);
    write_audio(json, fixture);
    writeln!(
        json,
        "        \"mutation\": {},",
        spec.mutation
            .map(|mutation| quoted(&mutation.to_string()))
            .unwrap_or_else(|| "null".to_owned())
    )
    .expect("write to String");
    write_optional_number(
        json,
        "mutation_byte_offset",
        fixture
            .applied_mutation
            .as_ref()
            .map(|mutation| mutation.byte_offset as u64),
        true,
    );
    writeln!(
        json,
        "        \"metadata_payload_bytes\": {}",
        spec.metadata_payload_bytes
    )
    .expect("write to String");
    writeln!(json, "      }}").expect("write to String");
    Ok(())
}

fn write_reference(json: &mut String, fixture: &GeneratedFixture) -> Result<(), String> {
    match &fixture.reference {
        Some(reference) => {
            writeln!(json, "      \"reference\": {{").expect("write to String");
            writeln!(json, "        \"file\": {},", quoted(&reference.file))
                .expect("write to String");
            writeln!(
                json,
                "        \"sha256\": {},",
                quoted(&sha256(&reference.path)?)
            )
            .expect("write to String");
            writeln!(
                json,
                "        \"compression\": {},",
                quoted(REFERENCE_COMPRESSION)
            )
            .expect("write to String");
            writeln!(json, "        \"backend\": {}", quoted(RAV1D_BACKEND_NAME))
                .expect("write to String");
            writeln!(json, "      }},").expect("write to String");
        }
        None if !fixture.spec.has_decoded_reference() => {
            writeln!(json, "      \"reference\": null,").expect("write to String");
        }
        None => {
            return Err(format!(
                "{} is decodable but has no rav1d reference",
                fixture.spec.file
            ));
        }
    }
    Ok(())
}

fn write_timings(json: &mut String, spec: &FixtureSpec) {
    let timestamps: Vec<i64> = spec.video.frames.iter().map(|frame| frame.pts_ms).collect();
    let durations: Vec<i64> = spec
        .video
        .frames
        .iter()
        .map(|frame| frame.duration_ms)
        .collect();
    writeln!(
        json,
        "        \"presentation_timestamps_ms\": {},",
        number_array(&timestamps)
    )
    .expect("write to String");
    writeln!(
        json,
        "        \"frame_durations_ms\": {},",
        number_array(&durations)
    )
    .expect("write to String");
}

fn write_dynamic_resize(json: &mut String, spec: &FixtureSpec) {
    match spec.video.dynamic_resize {
        Some(resize) => {
            let output_width = spec.video.width * 8 / u32::from(resize.denominator);
            let output_height = spec.video.height * 8 / u32::from(resize.denominator);
            writeln!(json, "        \"dynamic_resize\": {{").expect("write to String");
            writeln!(json, "          \"event_frame\": {},", resize.event_frame)
                .expect("write to String");
            writeln!(
                json,
                "          \"coded_dimensions_after_event\": [{output_width}, {output_height}]"
            )
            .expect("write to String");
            writeln!(json, "        }},").expect("write to String");
        }
        None => writeln!(json, "        \"dynamic_resize\": null,").expect("write to String"),
    }
}

fn write_audio(json: &mut String, fixture: &GeneratedFixture) {
    match fixture.spec.audio {
        Some(audio) => {
            writeln!(json, "        \"audio_codec\": \"Opus\",").expect("write to String");
            writeln!(
                json,
                "        \"audio_encoder\": {},",
                quoted(
                    fixture
                        .audio_controls
                        .as_ref()
                        .expect("audio spec has encoder controls")
                        .encoder,
                )
            )
            .expect("write to String");
            writeln!(json, "        \"audio_start_ms\": {},", audio.start_ms)
                .expect("write to String");
            writeln!(
                json,
                "        \"audio_duration_ms\": {},",
                audio.duration_ms
            )
            .expect("write to String");
            writeln!(json, "        \"audio_channels\": {},", audio.channels)
                .expect("write to String");
            let controls = fixture
                .audio_controls
                .as_ref()
                .expect("audio spec has encoder controls");
            writeln!(json, "        \"audio_encoder_controls\": {{").expect("write to String");
            writeln!(
                json,
                "          \"sample_rate_hz\": {},",
                controls.sample_rate_hz
            )
            .expect("write to String");
            writeln!(json, "          \"bitrate_bps\": {},", controls.bitrate_bps)
                .expect("write to String");
            writeln!(
                json,
                "          \"mapping_family\": {},",
                controls.mapping_family
            )
            .expect("write to String");
            writeln!(
                json,
                "          \"sample_format\": {},",
                quoted(controls.sample_format)
            )
            .expect("write to String");
            writeln!(
                json,
                "          \"frame_samples\": {}",
                controls.frame_samples
            )
            .expect("write to String");
            writeln!(json, "        }},").expect("write to String");
        }
        None => {
            writeln!(json, "        \"audio_codec\": null,").expect("write to String");
            writeln!(json, "        \"audio_encoder\": null,").expect("write to String");
            writeln!(json, "        \"audio_start_ms\": null,").expect("write to String");
            writeln!(json, "        \"audio_duration_ms\": null,").expect("write to String");
            writeln!(json, "        \"audio_channels\": null,").expect("write to String");
            writeln!(json, "        \"audio_encoder_controls\": null,").expect("write to String");
        }
    }
}

fn write_absent(
    json: &mut String,
    absent: &[AbsentFixture],
    absent_author_media: &[AbsentAuthorFixture],
) {
    writeln!(json, "  \"absent_fixtures\": [").expect("write to String");
    let total = absent.len() + absent_author_media.len();
    let mut index = 0;
    for fixture in absent {
        writeln!(json, "    {{").expect("write to String");
        writeln!(json, "      \"file\": {},", quoted(fixture.spec.file)).expect("write to String");
        writeln!(json, "      \"purpose\": {},", quoted(fixture.spec.purpose))
            .expect("write to String");
        writeln!(json, "      \"collection\": \"runtime matrix\",").expect("write to String");
        writeln!(json, "      \"reason\": {}", quoted(&fixture.reason)).expect("write to String");
        index += 1;
        writeln!(json, "    }}{}", if index == total { "" } else { "," }).expect("write to String");
    }
    for fixture in absent_author_media {
        writeln!(json, "    {{").expect("write to String");
        writeln!(json, "      \"file\": {},", quoted(fixture.spec.file)).expect("write to String");
        writeln!(json, "      \"purpose\": {},", quoted(fixture.spec.purpose))
            .expect("write to String");
        writeln!(json, "      \"collection\": \"author media\",").expect("write to String");
        writeln!(json, "      \"reason\": {}", quoted(&fixture.reason)).expect("write to String");
        index += 1;
        writeln!(json, "    }}{}", if index == total { "" } else { "," }).expect("write to String");
    }
    writeln!(json, "  ]").expect("write to String");
}

fn write_on_demand(json: &mut String, profile_set: ProfileSet) -> Result<(), String> {
    writeln!(json, "  \"on_demand\": [").expect("write to String");
    if profile_set == ProfileSet::CheckedIn {
        let specs = large_specs();
        for (index, spec) in specs.iter().enumerate() {
            writeln!(json, "    {{").expect("write to String");
            writeln!(json, "      \"file\": {},", quoted(spec.file)).expect("write to String");
            writeln!(json, "      \"purpose\": {},", quoted(spec.purpose))
                .expect("write to String");
            writeln!(
                json,
                "      \"coded_dimensions\": [{}, {}],",
                spec.video.width, spec.video.height
            )
            .expect("write to String");
            writeln!(
                json,
                "      \"command\": {}",
                quoted("cargo run --locked -p acacia-video-fixtures -- --large --output <target-directory>")
            )
            .expect("write to String");
            writeln!(
                json,
                "    }}{}",
                if index + 1 == specs.len() { "" } else { "," }
            )
            .expect("write to String");
        }
    }
    writeln!(json, "  ],").expect("write to String");
    Ok(())
}

fn write_optional_number(json: &mut String, name: &str, value: Option<u64>, comma: bool) {
    writeln!(
        json,
        "        {}: {}{}",
        quoted(name),
        value
            .map(|number| number.to_string())
            .unwrap_or_else(|| "null".to_owned()),
        if comma { "," } else { "" }
    )
    .expect("write to String");
}

fn write_optional_string(json: &mut String, name: &str, value: Option<&str>, comma: bool) {
    writeln!(
        json,
        "        {}: {}{}",
        quoted(name),
        value.map(quoted).unwrap_or_else(|| "null".to_owned()),
        if comma { "," } else { "" }
    )
    .expect("write to String");
}

fn number_array(values: &[i64]) -> String {
    let values = values
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{values}]")
}

fn string_array<T: AsRef<str>>(values: &[T]) -> String {
    let values = values
        .iter()
        .map(|value| quoted(value.as_ref()))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{values}]")
}

fn quoted(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            control if control.is_control() => {
                write!(escaped, "\\u{:04x}", control as u32).expect("write to String");
            }
            other => escaped.push(other),
        }
    }
    escaped.push('"');
    escaped
}

fn sha256(path: &Path) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("read {} for sha256: {error}", path.display()))?;
    Ok(sha256::digest_hex(&bytes))
}

fn version_string(version: u32) -> String {
    format!(
        "{}.{}.{}",
        version >> 16,
        (version >> 8) & 0xff,
        version & 0xff
    )
}
