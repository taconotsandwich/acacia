mod audio;
mod author;
#[cfg(test)]
mod author_inspect;
mod av1;
mod capability;
mod ebml;
mod generate;
#[cfg(test)]
mod inspect;
mod manifest;
// The shipping runtime must not acquire a hashing dependency just to verify
// test media, so the generator and provenance test compile one shared safe
// implementation from test-owned source.
#[path = "../../acacia-video/src/tests/decode/av1/sha256.rs"]
mod sha256;
mod spec;
mod video;

use std::path::PathBuf;

use capability::regeneration_summary;
use manifest::ProfileSet;

fn main() {
    if let Err(error) = run() {
        eprintln!("acacia-video-fixtures: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let arguments = parse_arguments(std::env::args_os().skip(1))?;
    if arguments.help {
        print_help();
        return Ok(());
    }
    ffmpeg_next::init().map_err(|error| format!("initialize FFmpeg: {error}"))?;
    let profile_set = if arguments.large {
        ProfileSet::Large
    } else {
        ProfileSet::Canonical
    };
    let output =
        match (arguments.output, arguments.large) {
            (Some(output), _) => output,
            (None, true) => return Err(
                "--large requires --output so large media cannot enter the repository by accident"
                    .to_owned(),
            ),
            (None, false) => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../acacia-video/src/decode/fixtures"),
        };
    let specs = match profile_set {
        ProfileSet::Canonical => spec::canonical_specs(),
        ProfileSet::Large => spec::large_specs(),
    };
    let generated = generate::generate_all(&output, specs)?;
    let author_media = match profile_set {
        ProfileSet::Canonical => author::generate_all(&output, spec::author_media_specs())?,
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
         The default writes the checked-in canonical matrix. --large writes one-frame \
         1080p and 4K profiles only to the requested target directory."
    );
}

#[cfg(test)]
mod tests;
