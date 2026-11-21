mod audio;
mod author;
#[cfg(test)]
#[path = "tests/author_inspect/mod.rs"]
mod author_inspect;
mod author_media_spec;
mod av1;
mod capability;
mod ebml;
mod generate;
#[cfg(test)]
#[path = "tests/inspect/mod.rs"]
mod inspect;
mod manifest;
mod reference;
// The shipping runtime must not acquire a hashing dependency just to verify
// test media, so the generator and provenance test compile one shared safe
// implementation from test-owned source.
#[path = "../../acacia-video/src/tests/decode/av1/sha256.rs"]
mod sha256;
mod spec;
mod video;

use std::path::PathBuf;
use std::process::ExitCode;

use capability::regeneration_summary;
use manifest::ProfileSet;

const UNAVAILABLE_EXIT_CODE: u8 = 77;

enum RunError {
    Unavailable(String),
    Failure(String),
}

impl From<String> for RunError {
    fn from(message: String) -> Self {
        Self::Failure(message)
    }
}

fn main() -> ExitCode {
    match with_codec_stack(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(RunError::Unavailable(reason)) => {
            eprintln!("acacia-video-fixtures: unavailable: {reason}");
            ExitCode::from(UNAVAILABLE_EXIT_CODE)
        }
        Err(RunError::Failure(error)) => {
            eprintln!("acacia-video-fixtures: {error}");
            ExitCode::FAILURE
        }
    }
}

fn with_codec_stack(
    operation: impl FnOnce() -> Result<(), RunError> + Send + 'static,
) -> Result<(), RunError> {
    // Native codec work exceeds the Windows executable's default 1 MiB stack.
    // Match the 2 MiB stack used by the generator's passing libtest fixtures.
    let worker = std::thread::Builder::new()
        .name("video-fixtures".into())
        .stack_size(2 * 1024 * 1024)
        .spawn(operation)
        .map_err(|error| RunError::Failure(format!("start fixture worker: {error}")))?;
    match worker.join() {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

fn run() -> Result<(), RunError> {
    let arguments = parse_arguments(std::env::args_os().skip(1))?;
    if arguments.help {
        print_help();
        return Ok(());
    }
    let profile_set = if arguments.large {
        ProfileSet::Large
    } else {
        ProfileSet::CheckedIn
    };
    let output =
        match (arguments.output, arguments.large) {
            (Some(output), _) => output,
            (None, true) => return Err(RunError::Failure(
                "--large requires --output so large media cannot enter the repository by accident"
                    .to_owned(),
            )),
            (None, false) => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../acacia-video/src/decode/fixtures"),
        };
    match profile_set {
        ProfileSet::CheckedIn => {
            ffmpeg_next::init()
                .map_err(|error| RunError::Failure(format!("initialize FFmpeg: {error}")))?;
        }
        ProfileSet::Large => {
            large_fixture_support().map_err(RunError::Unavailable)?;
        }
    }
    let specs = match profile_set {
        ProfileSet::CheckedIn => spec::checked_in_specs(),
        ProfileSet::Large => spec::large_specs(),
    };
    let mut generated = generate::generate_all(&output, specs)?;
    reference::generate_all(&mut generated)?;
    let author_media = match profile_set {
        ProfileSet::CheckedIn => author::generate_all(&output, spec::author_media_specs())?,
        ProfileSet::Large => author::GeneratedAuthorMedia::default(),
    };
    manifest::write_manifest(&output, &generated, &author_media, profile_set)?;
    let regenerated_names = generated
        .fixtures
        .iter()
        .map(|fixture| fixture.spec.file.to_owned())
        .chain(
            author_media
                .fixtures
                .iter()
                .map(|fixture| fixture.spec.file.to_owned()),
        )
        .collect::<Vec<_>>();
    let declined_names = generated
        .absent
        .iter()
        .map(|fixture| format!("{} ({})", fixture.spec.file, fixture.reason))
        .chain(
            author_media
                .absent
                .iter()
                .map(|fixture| format!("{} ({})", fixture.spec.file, fixture.reason)),
        )
        .collect::<Vec<_>>();
    eprintln!(
        "{}",
        regeneration_summary("fixture", &regenerated_names, &declined_names)
    );
    eprintln!(
        "wrote fixture manifest {}",
        output.join(manifest::MANIFEST_FILE).display()
    );
    Ok(())
}

fn large_fixture_support() -> Result<(), String> {
    ffmpeg_next::init()
        .map_err(|error| format!("FFmpeg initialization failed for --large: {error}"))?;
    if ffmpeg_next::encoder::find_by_name("libsvtav1").is_none() {
        return Err("the FFmpeg build has no libsvtav1 encoder required by --large".to_owned());
    }
    Ok(())
}

#[derive(Default)]
struct Arguments {
    output: Option<PathBuf>,
    large: bool,
    help: bool,
}

fn parse_arguments(
    arguments: impl IntoIterator<Item = std::ffi::OsString>,
) -> Result<Arguments, String> {
    let mut parsed = Arguments::default();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--output") => {
                let output = arguments
                    .next()
                    .ok_or_else(|| "--output needs a directory".to_owned())?;
                if parsed.output.replace(PathBuf::from(output)).is_some() {
                    return Err("--output may be provided only once".to_owned());
                }
            }
            Some("--large") => parsed.large = true,
            Some("--help" | "-h") => parsed.help = true,
            Some(other) => return Err(format!("unknown argument {other}")),
            None => return Err("arguments must be valid UTF-8".to_owned()),
        }
    }
    Ok(parsed)
}

fn print_help() {
    println!(
        "Generate Acacia's runtime and author-media video fixtures.\n\n\
         Usage:\n  acacia-video-fixtures [--output DIR]\n  \
         acacia-video-fixtures --large --output DIR\n\n\
         The default writes the checked-in runtime and Vulkan hardware-conformance matrix. \
         --large writes one-frame \
         1080p and 4K profiles only to the requested target directory."
    );
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
