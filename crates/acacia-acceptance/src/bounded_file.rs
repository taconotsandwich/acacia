use std::{
    fs::{File, OpenOptions},
    io::{self, Read as _},
    path::Path,
};

/// Reads one regular-file snapshot through a single no-follow file handle.
///
/// This proves the leaf was not followed, every byte and both length observations
/// came from the same handle, the caller's byte bound held, and the length did
/// not change while reading. It does not claim immunity to same-length in-place
/// writes. Callers must establish writer quiescence through their owned-workspace
/// and process-drain boundary before treating the returned bytes as authoritative.
pub(crate) fn read_bounded_nofollow_regular_file(
    path: &Path,
    label: &str,
    max_bytes: u64,
    expected_length: Option<u64>,
) -> io::Result<Vec<u8>> {
    read_bounded_nofollow_regular_file_after_open(
        path,
        label,
        max_bytes,
        expected_length,
        || Ok(()),
    )
}

fn read_bounded_nofollow_regular_file_after_open(
    path: &Path,
    label: &str,
    max_bytes: u64,
    expected_length: Option<u64>,
    after_open: impl FnOnce() -> io::Result<()>,
) -> io::Result<Vec<u8>> {
    if let Some(expected_length) =
        expected_length.filter(|expected_length| *expected_length > max_bytes)
    {
        return Err(invalid_data(format!(
            "{label} `{}` expected length {expected_length} exceeds the {max_bytes}-byte limit",
            path.display()
        )));
    }

    let file = open_readonly_no_follow(path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "open {label} `{}` without following links: {error}",
                path.display()
            ),
        )
    })?;
    let before = file.metadata().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("inspect open {label} `{}`: {error}", path.display()),
        )
    })?;
    validate_open_metadata(path, label, max_bytes, &before)?;
    if let Some(expected_length) =
        expected_length.filter(|expected_length| before.len() != *expected_length)
    {
        return Err(invalid_data(format!(
            "{label} `{}` length {} differs from expected {expected_length}",
            path.display(),
            before.len()
        )));
    }

    after_open()?;
    let read_limit = before.len().checked_add(1).ok_or_else(|| {
        invalid_data(format!(
            "{label} `{}` read limit overflowed",
            path.display()
        ))
    })?;
    let capacity = usize::try_from(read_limit).map_err(|_| {
        invalid_data(format!(
            "{label} `{}` read limit does not fit this host",
            path.display()
        ))
    })?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(capacity).map_err(|error| {
        io::Error::other(format!(
            "reserve bounded {label} buffer for `{}`: {error}",
            path.display()
        ))
    })?;
    (&file)
        .take(read_limit)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("read {label} `{}`: {error}", path.display()),
            )
        })?;
    let byte_length = u64::try_from(bytes.len()).map_err(|_| {
        invalid_data(format!(
            "{label} `{}` length overflowed u64",
            path.display()
        ))
    })?;
    if byte_length > max_bytes {
        return Err(invalid_data(format!(
            "{label} `{}` exceeded the {max_bytes}-byte limit while reading",
            path.display()
        )));
    }

    let after = file.metadata().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "reinspect open {label} `{}` after reading: {error}",
                path.display()
            ),
        )
    })?;
    validate_open_metadata(path, label, max_bytes, &after)?;
    if before.len() != byte_length || after.len() != byte_length {
        return Err(invalid_data(format!(
            "{label} `{}` changed length while reading: before {}, read {byte_length}, after {}",
            path.display(),
            before.len(),
            after.len()
        )));
    }
    Ok(bytes)
}

fn validate_open_metadata(
    path: &Path,
    label: &str,
    max_bytes: u64,
    metadata: &std::fs::Metadata,
) -> io::Result<()> {
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(invalid_data(format!(
            "open {label} `{}` is not a regular file",
            path.display()
        )));
    }
    if metadata.len() > max_bytes {
        return Err(invalid_data(format!(
            "open {label} `{}` length {} exceeds the {max_bytes}-byte limit",
            path.display(),
            metadata.len()
        )));
    }
    Ok(())
}

fn open_readonly_no_follow(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;

        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

fn invalid_data(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
#[path = "tests/bounded_file/mod.rs"]
mod tests;
