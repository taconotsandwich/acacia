mod audio;
mod av1;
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
    let profile_set = match (arguments.large, arguments.hardware) {
        (false, false) => ProfileSet::Canonical,
        (true, false) => ProfileSet::Large,
        (false, true) => ProfileSet::Hardware,
        (true, true) => return Err("--large and --hardware are mutually exclusive".to_owned()),
    };
    let output = match (arguments.output, profile_set) {
        (Some(output), _) => output,
        (None, ProfileSet::Large) => {
            return Err(
                "--large requires --output so large media cannot enter the repository by accident"
                    .to_owned(),
            )
        }
        (None, ProfileSet::Canonical | ProfileSet::Hardware) => {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../acacia-video/src/decode/fixtures")
        }
    };
    let specs = match profile_set {
        ProfileSet::Canonical => spec::canonical_specs(),
        ProfileSet::Large => spec::large_specs(),
        ProfileSet::Hardware => spec::hardware_specs(),
    };
    let generated = generate::generate_all(&output, specs)?;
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
            ProfileSet::Hardware => "Vulkan hardware-conformance",
        },
        output.join(manifest::manifest_file(profile_set)).display()
    );
    Ok(())
}

#[derive(Default)]
struct Arguments {
    output: Option<PathBuf>,
    large: bool,
    hardware: bool,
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
            Some("--hardware") => parsed.hardware = true,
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
         acacia-video-fixtures --large --output DIR\n  \
         acacia-video-fixtures --hardware [--output DIR]\n\n\
         The default writes the checked-in canonical matrix. --large writes one-frame \
         1080p and 4K profiles only to the requested target directory. --hardware writes \
         the checked-in Vulkan hardware-conformance fixture."
    );
}

#[cfg(test)]
mod tests;
