use std::{fmt::Write as FmtWrite, io::Read, path::Path};

use sha2::{Digest, Sha256};

use acacia_dev_support::process::{VERIFIER_HELPER_TIMEOUT, run_captured_command};

pub(crate) fn whole_tree_source_identity(root: &Path) -> Result<String, String> {
    source_identity(root, &[String::from(".")])
}

fn source_identity(root: &Path, pathspecs: &[String]) -> Result<String, String> {
    let paths = acacia_dev_support::git_source_files::enumerate(
        root,
        std::iter::once("--").chain(pathspecs.iter().map(String::as_str)),
        "list Git-visible source inputs",
        "Git-visible source path is not UTF-8",
        |command| run_captured_command(command, VERIFIER_HELPER_TIMEOUT),
        Some,
    )
    .map_err(|error| error.to_string())?;

    let mut hasher = Sha256::new();
    hasher.update(b"acacia-whole-tree-source\0");
    for relative in paths {
        update_digest_field(&mut hasher, relative.as_bytes());
        update_source_path(&mut hasher, &root.join(&relative))?;
    }
    Ok(finish_sha256(hasher))
}

fn update_source_path(hasher: &mut Sha256, path: &Path) -> Result<(), String> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            update_digest_field(hasher, b"missing");
            return Ok(());
        }
        Err(error) => return Err(format!("inspect source input {}: {error}", path.display())),
    };

    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        update_digest_field(hasher, b"symlink");
        let target =
            std::fs::read_link(path).map_err(|error| format!("read source symlink {}: {error}", path.display()))?;
        update_digest_field(hasher, target.as_os_str().as_encoded_bytes());
        return Ok(());
    }
    if !file_type.is_file() {
        return Err(format!(
            "Git-visible source input is not a file or symlink: {}",
            path.display()
        ));
    }

    update_digest_field(hasher, b"file");
    update_digest_field(hasher, &source_file_mode(&metadata).to_be_bytes());
    let content = file_sha256(path)?;
    update_digest_field(hasher, &content);
    Ok(())
}

#[cfg(unix)]
fn source_file_mode(metadata: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;

    metadata.permissions().mode() & 0o111
}

#[cfg(not(unix))]
fn source_file_mode(_metadata: &std::fs::Metadata) -> u32 {
    0
}

fn file_sha256(path: &Path) -> Result<[u8; 32], String> {
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("read source input {}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("read source input {}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher.finalize().into())
}

fn update_digest_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

fn finish_sha256(hasher: Sha256) -> String {
    let mut encoded = String::with_capacity(64);
    for byte in hasher.finalize() {
        write!(&mut encoded, "{byte:02x}").expect("writing to a String cannot fail");
    }
    encoded
}
