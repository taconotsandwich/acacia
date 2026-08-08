use std::{fmt::Write as FmtWrite, path::Path};

use sha2::{Digest, Sha256};

include!(concat!(env!("OUT_DIR"), "/verifier_sources.rs"));

pub(crate) fn verifier_source_identity_error(root: &Path) -> Option<String> {
    let disk_sources = match disk_sources(root) {
        Ok(sources) => sources,
        Err(reason) => return Some(reason),
    };
    let compiled = compiled_verifier_identity();
    let current = framed_identity(
        disk_sources
            .iter()
            .map(|(path, source)| (path.as_str(), source.as_slice())),
    );
    if compiled == current {
        return None;
    }

    let differing = verifier_sources()
        .zip(&disk_sources)
        .filter_map(|((path, compiled), (_, current))| {
            (compiled.as_bytes() != current.as_slice()).then_some(path)
        })
        .collect::<Vec<_>>();
    Some(format!(
        "running verifier was compiled from different source bytes (compiled={compiled}, current={current}, differing={differing:?}); rebuild and rerun from a stable tree"
    ))
}

pub(crate) fn compiled_verifier_identity() -> String {
    framed_identity(verifier_sources().map(|(path, source)| (path, source.as_bytes())))
}

fn disk_sources(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    verifier_sources()
        .map(|(relative, _)| {
            let path = root.join(relative);
            std::fs::read(&path)
                .map(|bytes| (relative.to_string(), bytes))
                .map_err(|error| {
                    format!(
                        "read verifier implementation source {}: {error}",
                        path.display()
                    )
                })
        })
        .collect()
}

fn verifier_sources() -> impl Iterator<Item = (&'static str, &'static str)> {
    VERIFIER_SOURCES.iter().copied()
}

fn framed_identity<'a>(sources: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> String {
    let mut hasher = Sha256::new();
    update_field(&mut hasher, b"acacia-verifier-source-identity-v1");
    for (path, source) in sources {
        update_field(&mut hasher, path.as_bytes());
        update_field(&mut hasher, source);
    }
    let mut encoded = String::with_capacity(64);
    for byte in hasher.finalize() {
        write!(&mut encoded, "{byte:02x}").expect("writing to a String cannot fail");
    }
    encoded
}

fn update_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

#[cfg(test)]
pub(crate) fn compiled_verifier_sources() -> Vec<(std::path::PathBuf, &'static [u8])> {
    verifier_sources()
        .map(|(path, source)| (std::path::PathBuf::from(path), source.as_bytes()))
        .collect()
}

#[cfg(test)]
pub(crate) fn identity_for_test(sources: &[(&str, &[u8])]) -> String {
    framed_identity(sources.iter().copied())
}
