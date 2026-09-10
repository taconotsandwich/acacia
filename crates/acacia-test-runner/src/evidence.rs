use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};

use acacia_test::{
    EvidenceRequest, EvidenceResponse, TestResult, EVIDENCE_CHUNK_BYTES, EVIDENCE_MAX_FILE_BYTES,
    EVIDENCE_MAX_TRANSFER_BYTES,
};

pub(crate) fn upload_baselines(
    project: &Path,
    exchange: &mut impl FnMut(EvidenceRequest) -> Result<EvidenceResponse, String>,
) -> Result<(), String> {
    let project = project.canonicalize().map_err(error)?;
    let root = project.join("tests/baselines");
    if !root.exists() && !root.is_symlink() {
        return Ok(());
    }
    if !root.canonicalize().map_err(error)?.starts_with(&project) {
        return Err("remote baselines escape the project root".into());
    }
    let mut pending = vec![root];
    let mut total = 0;
    while let Some(path) = pending.pop() {
        let metadata = fs::symlink_metadata(&path).map_err(error)?;
        if metadata.is_symlink() {
            return Err("remote baselines cannot contain symlinks".into());
        }
        if metadata.is_dir() {
            for entry in fs::read_dir(&path).map_err(error)? {
                pending.push(entry.map_err(error)?.path());
            }
            continue;
        }
        if !metadata.is_file() || metadata.len() > EVIDENCE_MAX_FILE_BYTES as u64 {
            return Err("remote baseline must be a regular file of at most 64 MiB".into());
        }
        total += metadata.len();
        if total > EVIDENCE_MAX_TRANSFER_BYTES as u64 {
            return Err("remote baselines exceed the 256 MiB transfer budget".into());
        }
        let remote = Path::new("/project")
            .join(path.strip_prefix(&project).map_err(error)?)
            .to_string_lossy()
            .replace('\\', "/");
        let mut file = File::open(&path).map_err(error)?;
        let mut offset = 0;
        loop {
            let remaining = metadata.len() - offset;
            let count = remaining.min(EVIDENCE_CHUNK_BYTES as u64);
            let mut bytes = Vec::new();
            file.by_ref()
                .take(count)
                .read_to_end(&mut bytes)
                .map_err(error)?;
            if bytes.len() as u64 != count {
                return Err("baseline changed while uploading".into());
            }
            match exchange(EvidenceRequest::Write {
                path: remote.clone(),
                offset,
                bytes,
            })? {
                EvidenceResponse::Written => {}
                _ => return Err("worker did not acknowledge baseline upload".into()),
            }
            offset += count;
            if offset == metadata.len() {
                break;
            }
        }
        if file.read(&mut [0]).map_err(error)? != 0 {
            return Err("baseline grew while uploading".into());
        }
    }
    Ok(())
}

pub(crate) fn retain_evidence(
    project: &Path,
    artifacts: &Path,
    update: bool,
    result: &mut TestResult,
    exchange: &mut impl FnMut(EvidenceRequest) -> Result<EvidenceResponse, String>,
) -> Result<(), String> {
    let EvidenceResponse::Files { files } = exchange(EvidenceRequest::List)? else {
        return Err("worker omitted its evidence manifest".into());
    };
    let mut total = 0;
    let mut downloaded = BTreeSet::new();
    for file in files {
        let remote = Path::new(&file.path);
        let destination = if let Ok(relative) = remote.strip_prefix("/artifacts") {
            destination(artifacts, relative)?
        } else if let Ok(relative) = remote.strip_prefix("/project/tests/baselines") {
            if !update {
                continue;
            }
            destination(project, &Path::new("tests/baselines").join(relative))?
        } else {
            return Err("worker returned evidence outside its virtual roots".into());
        };
        if file.size > EVIDENCE_MAX_FILE_BYTES as u64 {
            return Err("worker evidence file exceeds 64 MiB".into());
        }
        total += file.size;
        if total > EVIDENCE_MAX_TRANSFER_BYTES as u64 {
            return Err("worker evidence exceeds the 256 MiB transfer budget".into());
        }
        if !downloaded.insert(destination.clone()) {
            return Err("worker repeated an evidence destination".into());
        }
        let mut bytes = Vec::new();
        loop {
            let EvidenceResponse::Chunk { bytes: chunk, eof } = exchange(EvidenceRequest::Read {
                path: file.path.clone(),
                offset: bytes.len() as u64,
            })?
            else {
                return Err("worker omitted evidence bytes".into());
            };
            if chunk.len() > EVIDENCE_CHUNK_BYTES
                || (chunk.is_empty() && !eof)
                || bytes.len().saturating_add(chunk.len()) as u64 > file.size
            {
                return Err("worker returned inconsistent evidence chunks".into());
            }
            bytes.extend_from_slice(&chunk);
            if eof {
                break;
            }
        }
        if bytes.len() as u64 != file.size {
            return Err("worker evidence size does not match its manifest".into());
        }
        fs::write(destination, bytes).map_err(error)?;
    }
    for artifact in &mut result.artifacts {
        let relative = Path::new(artifact)
            .strip_prefix("/artifacts")
            .map_err(error)?;
        let path = destination(artifacts, relative)?;
        if !downloaded.contains(&path) {
            return Err("worker omitted a declared artifact from its evidence manifest".into());
        }
        *artifact = path.to_string_lossy().into_owned();
    }
    Ok(())
}

fn destination(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("invalid worker evidence path".into());
    }
    let root = root.canonicalize().map_err(error)?;
    let path = root.join(relative);
    let mut existing = path.as_path();
    while !existing.exists() && !existing.is_symlink() {
        existing = existing.parent().ok_or("evidence has no parent")?;
    }
    if !existing.canonicalize().map_err(error)?.starts_with(&root) || path.is_symlink() {
        return Err("worker evidence destination escapes its root".into());
    }
    fs::create_dir_all(path.parent().ok_or("evidence has no parent")?).map_err(error)?;
    Ok(path)
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
#[path = "tests/evidence.rs"]
mod tests;
