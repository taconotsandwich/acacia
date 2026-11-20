use std::{fs::File, io, path::Path};

pub(super) struct Identity {
    device: u64,
    file: u64,
    links: u64,
}

impl Identity {
    pub(super) fn same_file(&self, other: &Self) -> bool {
        self.device == other.device && self.file == other.file
    }

    pub(super) fn has_single_link(&self) -> bool {
        self.links == 1
    }

    #[cfg(unix)]
    pub(super) fn at(path: &Path) -> io::Result<Self> {
        Self::from_metadata(std::fs::symlink_metadata(path)?)
    }

    #[cfg(unix)]
    pub(super) fn of(file: &File) -> io::Result<Self> {
        Self::from_metadata(file.metadata()?)
    }

    #[cfg(unix)]
    fn from_metadata(metadata: std::fs::Metadata) -> io::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            device: metadata.dev(),
            file: metadata.ino(),
            links: metadata.nlink(),
        })
    }

    #[cfg(windows)]
    pub(super) fn at(path: &Path) -> io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        };
        let file = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        Self::of(&file)
    }

    #[cfg(windows)]
    pub(super) fn of(file: &File) -> io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: the file owns a live handle and info is writable storage for
        // the API's output. It is read only after the call reports success.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: GetFileInformationByHandle initialized info on success.
        let info = unsafe { info.assume_init() };
        Ok(Self {
            device: u64::from(info.dwVolumeSerialNumber),
            file: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            links: u64::from(info.nNumberOfLinks),
        })
    }

    #[cfg(not(any(unix, windows)))]
    pub(super) fn at(_path: &Path) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    #[cfg(not(any(unix, windows)))]
    pub(super) fn of(_file: &File) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
