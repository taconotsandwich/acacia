use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::spec::{AuthorMediaKind, AuthorMediaSpec};

const VIDEO_SOURCE: &str = "testsrc2=size=64x64:rate=5:duration=0.4";
const AUDIO_SOURCE: &str = "sine=frequency=440:sample_rate=48000:duration=0.4";

/// Complete result of generating the checked-in author-media collection.
#[derive(Default)]
pub(super) struct GeneratedAuthorMedia {
    /// Sources that were encoded and inspected successfully.
    pub(super) fixtures: Vec<GeneratedAuthorFixture>,
    /// Sources the installed FFmpeg build could not encode.
    pub(super) absent: Vec<AbsentAuthorFixture>,
}

/// One generated source and the command that produced it.
pub(super) struct GeneratedAuthorFixture {
    /// Declarative source contract.
    pub(super) spec: AuthorMediaSpec,
    /// Completed path used for hashing and property inspection.
    pub(super) path: PathBuf,
    /// FFmpeg arguments with a stable output placeholder.
    pub(super) arguments: Vec<String>,
    /// First line printed by the generating FFmpeg executable.
    pub(super) ffmpeg_version: String,
}

/// An author source omitted because a named encoder was unavailable.
pub(super) struct AbsentAuthorFixture {
    /// Declarative source contract retained for the manifest.
    pub(super) spec: AuthorMediaSpec,
    /// Capability failure naming every missing encoder.
    pub(super) reason: String,
}

/// Generate every author-media specification without substituting codecs.
pub(super) fn generate_all(
    output: &Path,
    specs: Vec<AuthorMediaSpec>,
) -> Result<GeneratedAuthorMedia, String> {
    fs::create_dir_all(output.join("author")).map_err(|error| {
        format!(
            "create author fixture directory {}: {error}",
            output.join("author").display()
        )
    })?;
    let ffmpeg_version = ffmpeg_version()?;
    let available_encoders = ffmpeg_encoders()?;
    let mut generated = GeneratedAuthorMedia::default();

    for spec in specs {
        let missing = spec
            .kind
            .encoders()
            .iter()
            .copied()
            .filter(|name| !available_encoders.contains(*name))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            let path = output.join(spec.file);
            remove_if_present(&path)?;
            generated.absent.push(AbsentAuthorFixture {
                reason: format!(
                    "the ffmpeg executable has no {} encoder{}",
                    missing.join(", "),
                    if missing.len() == 1 { "" } else { "s" }
                ),
                spec,
            });
            continue;
        }

        let path = output.join(spec.file);
        let arguments = arguments(spec.kind, &path);
        let output = Command::new("ffmpeg")
            .args(&arguments)
            .output()
            .map_err(|error| format!("run ffmpeg for {}: {error}", spec.file))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            remove_if_present(&path)?;
            return Err(format!(
                "ffmpeg failed to generate {} with {}: {}",
                spec.file,
                spec.kind.encoders().join(", "),
                stderr.trim()
            ));
        }
        let metadata = fs::metadata(&path)
            .map_err(|error| format!("read generated {} metadata: {error}", path.display()))?;
        if metadata.len() == 0 {
            return Err(format!("ffmpeg generated an empty {}", path.display()));
        }

        let mut recorded_arguments = arguments;
        let recorded_output = recorded_arguments
            .last_mut()
            .expect("every ffmpeg recipe ends with its output path");
        *recorded_output = "<output>".to_owned();
        generated.fixtures.push(GeneratedAuthorFixture {
            spec,
            path,
            arguments: recorded_arguments,
            ffmpeg_version: ffmpeg_version.clone(),
        });
    }

    Ok(generated)
}

fn ffmpeg_encoders() -> Result<BTreeSet<String>, String> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map_err(|error| format!("run ffmpeg -encoders: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg -encoders failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = String::from_utf8(output.stdout)
        .map_err(|error| format!("ffmpeg -encoders was not UTF-8: {error}"))?;
    let encoders = stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            let name = fields.next()?;
            (flags.len() == 6
                && matches!(flags.as_bytes().first(), Some(b'V' | b'A' | b'S'))
                && name != "=")
                .then(|| name.to_owned())
        })
        .collect::<BTreeSet<_>>();
    if encoders.is_empty() {
        return Err("ffmpeg -encoders reported no named encoders".to_owned());
    }
    Ok(encoders)
}

fn ffmpeg_version() -> Result<String, String> {
    let output = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map_err(|error| format!("run ffmpeg -version: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg -version failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("ffmpeg -version was not UTF-8: {error}"))?
        .lines()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| "ffmpeg -version printed no version line".to_owned())
}

fn arguments(kind: AuthorMediaKind, output: &Path) -> Vec<String> {
    let mut arguments = ["-y", "-nostdin", "-hide_banner", "-loglevel", "error"]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    match kind {
        AuthorMediaKind::H264AacMp4 => {
            add_video_and_audio_inputs(&mut arguments);
            extend(
                &mut arguments,
                &[
                    "-map",
                    "0:v:0",
                    "-map",
                    "1:a:0",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-crf",
                    "35",
                    "-pix_fmt",
                    "yuv420p",
                    "-g",
                    "5",
                    "-threads",
                    "1",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "64k",
                    "-shortest",
                    "-movflags",
                    "+faststart",
                    "-f",
                    "mp4",
                ],
            );
        }
        AuthorMediaKind::Vp9OpusWebM | AuthorMediaKind::WebMNamedMp4 => {
            add_video_and_audio_inputs(&mut arguments);
            extend(
                &mut arguments,
                &[
                    "-map",
                    "0:v:0",
                    "-map",
                    "1:a:0",
                    "-c:v",
                    "libvpx-vp9",
                    "-deadline",
                    "realtime",
                    "-cpu-used",
                    "8",
                    "-crf",
                    "40",
                    "-b:v",
                    "0",
                    "-pix_fmt",
                    "yuv420p",
                    "-g",
                    "5",
                    "-threads",
                    "1",
                    "-c:a",
                    "libopus",
                    "-b:a",
                    "64k",
                    "-shortest",
                    "-f",
                    "webm",
                ],
            );
        }
        AuthorMediaKind::HevcMp4 => {
            add_video_input(&mut arguments, VIDEO_SOURCE);
            extend(
                &mut arguments,
                &[
                    "-map",
                    "0:v:0",
                    "-c:v",
                    "libx265",
                    "-preset",
                    "ultrafast",
                    "-crf",
                    "35",
                    "-pix_fmt",
                    "yuv420p",
                    "-x265-params",
                    "pools=1:frame-threads=1:log-level=error",
                    "-tag:v",
                    "hvc1",
                    "-an",
                    "-movflags",
                    "+faststart",
                    "-f",
                    "mp4",
                ],
            );
        }
        AuthorMediaKind::AnimatedGif => {
            add_video_input(&mut arguments, "testsrc2=size=64x64:rate=5:duration=0.6");
            extend(
                &mut arguments,
                &["-map", "0:v:0", "-c:v", "gif", "-an", "-f", "gif"],
            );
        }
        AuthorMediaKind::AudioOnlyWebM => {
            add_audio_input(&mut arguments);
            extend(
                &mut arguments,
                &[
                    "-map", "0:a:0", "-c:a", "libopus", "-b:a", "64k", "-vn", "-f", "webm",
                ],
            );
        }
        AuthorMediaKind::TenBitAv1WebM => {
            add_video_input(&mut arguments, VIDEO_SOURCE);
            extend(
                &mut arguments,
                &[
                    "-map",
                    "0:v:0",
                    "-c:v",
                    "libsvtav1",
                    "-preset",
                    "9",
                    "-crf",
                    "35",
                    "-pix_fmt",
                    "yuv420p10le",
                    "-svtav1-params",
                    "keyint=5:pred-struct=1:lp=1",
                    "-an",
                    "-f",
                    "webm",
                ],
            );
        }
    }

    arguments.push(output.to_string_lossy().into_owned());
    arguments
}

/// Return the exact command arguments written to provenance for one recipe.
#[cfg(test)]
pub(super) fn recorded_arguments(kind: AuthorMediaKind) -> Vec<String> {
    arguments(kind, Path::new("<output>"))
}

fn add_video_and_audio_inputs(arguments: &mut Vec<String>) {
    add_video_input(arguments, VIDEO_SOURCE);
    add_audio_input(arguments);
}

fn add_video_input(arguments: &mut Vec<String>, source: &str) {
    extend(arguments, &["-f", "lavfi", "-i", source]);
}

fn add_audio_input(arguments: &mut Vec<String>) {
    extend(arguments, &["-f", "lavfi", "-i", AUDIO_SOURCE]);
}

fn extend(arguments: &mut Vec<String>, values: &[&str]) {
    arguments.extend(values.iter().map(|value| (*value).to_owned()));
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "remove unavailable author fixture {}: {error}",
            path.display()
        )),
    }
}
