mod audio;
mod av1;
mod ebml;
mod generate;
#[cfg(test)]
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
    let mut generated = generate::generate_all(&output, specs)?;
    reference::generate_all(&mut generated)?;
    manifest::write_manifest(&output, &generated, profile_set)?;
    for absent in &generated.absent {
        eprintln!("omitted {}: {}", absent.spec.file, absent.reason);
    }
    eprintln!(
        "generated {} {} fixture(s) and {}",
        generated.fixtures.len(),
        match profile_set {
            ProfileSet::Canonical => "canonical",
            ProfileSet::Large => "on-demand large",
        },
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
        "Generate Acacia's AV1/Opus runtime fixtures.\n\n\
         Usage:\n  acacia-video-fixtures [--output DIR]\n  \
         acacia-video-fixtures --large --output DIR\n\n\
         The default writes the checked-in canonical matrix. --large writes one-frame \
         1080p and 4K profiles only to the requested target directory."
    );
}

#[cfg(test)]
mod tests;
