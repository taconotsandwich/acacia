use std::path::{Path, PathBuf};

use object::read::elf::{Dyn, ElfFile, FileHeader, ProgramHeader};
use object::read::macho::{MachHeader, MachOFile};
use object::{FileKind, Object, elf, macho};

#[derive(Debug, thiserror::Error)]
pub enum ImporterDependencyError {
    #[error("failed to inspect native plugin {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid native plugin image {path}: {reason}")]
    InvalidImage { path: PathBuf, reason: String },
    #[error(
        "unsupported native plugin image {path}: {format}; use a single ELF, Mach-O, or PE library and statically link private dependencies"
    )]
    UnsupportedFormat { path: PathBuf, format: String },
    #[error(
        "native plugin {path} imports unsupported dependency '{dependency}'; only the supported OS/compiler runtime libraries are permitted, so statically link private dependencies"
    )]
    UnsupportedDependency { path: PathBuf, dependency: String },
    #[error(
        "native plugin {path} forwards an export to '{dependency}'; forwarded exports are unsupported, so statically link private dependencies and export entry points from the plugin image"
    )]
    UnsupportedForwardedExport { path: PathBuf, dependency: String },
    #[error(
        "native plugin {path} embeds unsupported runtime search path '{search_path}'; remove embedded search paths and statically link private dependencies"
    )]
    UnsupportedSearchPath { path: PathBuf, search_path: String },
}

#[derive(Clone, Copy)]
enum Platform {
    Elf,
    MachO { system_frameworks: bool },
    Pe,
}

// Verified importer snapshots contain one file. Their declared native imports
// must use this deliberately narrow platform-runtime contract; arbitrary SDK
// libraries, embedded search paths, and multi-image containers are unsupported.
// This inspects static loader metadata, not later dlopen/LoadLibrary calls or
// the host's runtime search environment. It does not attest dependency bytes.
pub fn validate_importer_dependencies(path: &Path) -> Result<(), ImporterDependencyError> {
    validate_dependencies(path, false)
}

/// The same contract for a plugin the editor loads, which may also link the
/// public frameworks every macOS has, such as Metal or AppKit.
pub fn validate_editor_plugin_dependencies(path: &Path) -> Result<(), ImporterDependencyError> {
    validate_dependencies(path, true)
}

fn validate_dependencies(
    path: &Path,
    system_frameworks: bool,
) -> Result<(), ImporterDependencyError> {
    let bytes = std::fs::read(path).map_err(|source| ImporterDependencyError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let parse_error = |error: object::Error| invalid(path, error.to_string());
    match FileKind::parse(bytes.as_slice()).map_err(parse_error)? {
        FileKind::Elf32 => validate_elf(
            path,
            &object::read::elf::ElfFile32::<object::Endianness>::parse(bytes.as_slice())
                .map_err(parse_error)?,
        ),
        FileKind::Elf64 => validate_elf(
            path,
            &object::read::elf::ElfFile64::<object::Endianness>::parse(bytes.as_slice())
                .map_err(parse_error)?,
        ),
        FileKind::MachO32 => validate_macho(
            path,
            &object::read::macho::MachOFile32::<object::Endianness>::parse(bytes.as_slice())
                .map_err(parse_error)?,
            system_frameworks,
        ),
        FileKind::MachO64 => validate_macho(
            path,
            &object::read::macho::MachOFile64::<object::Endianness>::parse(bytes.as_slice())
                .map_err(parse_error)?,
            system_frameworks,
        ),
        FileKind::Pe32 => validate_imports(
            path,
            &object::read::pe::PeFile32::parse(bytes.as_slice()).map_err(parse_error)?,
            Platform::Pe,
        ),
        FileKind::Pe64 => validate_imports(
            path,
            &object::read::pe::PeFile64::parse(bytes.as_slice()).map_err(parse_error)?,
            Platform::Pe,
        ),
        kind => Err(ImporterDependencyError::UnsupportedFormat {
            path: path.to_path_buf(),
            format: format!("{kind:?}"),
        }),
    }
}

fn invalid(path: &Path, reason: impl Into<String>) -> ImporterDependencyError {
    ImporterDependencyError::InvalidImage {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

fn dependency(path: &Path, platform: Platform, name: &[u8]) -> Result<(), ImporterDependencyError> {
    let name =
        core::str::from_utf8(name).map_err(|_| invalid(path, "dependency name is not UTF-8"))?;
    if allowed_dependency(platform, name) {
        Ok(())
    } else {
        Err(ImporterDependencyError::UnsupportedDependency {
            path: path.to_path_buf(),
            dependency: name.to_owned(),
        })
    }
}

fn validate_imports<'data>(
    path: &Path,
    file: &impl Object<'data>,
    platform: Platform,
) -> Result<(), ImporterDependencyError> {
    // object includes both ordinary and delay-load PE import descriptors.
    for library in file
        .import_libraries()
        .map_err(|error| invalid(path, error.to_string()))?
    {
        let library = library.map_err(|error| invalid(path, error.to_string()))?;
        dependency(path, platform, library.name())?;
    }
    if matches!(platform, Platform::Pe) {
        // PE export forwarding can load another DLL on GetProcAddress even
        // when the image has no import descriptors. Entry points must reside
        // in the attested importer image rather than a forwarding target.
        for export in file
            .exports()
            .map_err(|error| invalid(path, error.to_string()))?
        {
            let export = export.map_err(|error| invalid(path, error.to_string()))?;
            if let object::ExportTarget::Reexport { library, .. } = export.target() {
                return Err(ImporterDependencyError::UnsupportedForwardedExport {
                    path: path.to_path_buf(),
                    dependency: String::from_utf8_lossy(library).into_owned(),
                });
            }
        }
    }
    Ok(())
}

fn validate_elf<Elf: FileHeader>(
    path: &Path,
    file: &ElfFile<'_, Elf>,
) -> Result<(), ImporterDependencyError> {
    // Inspect PT_DYNAMIC rather than SHT_DYNAMIC: section headers can be
    // stripped while the loader still resolves all program-header imports.
    let endian = file.endian();
    let segments = file.elf_program_headers();
    let mut dynamic = None;
    for segment in segments {
        if let Some(entries) = segment
            .dynamic(endian, file.data())
            .map_err(|error| invalid(path, error.to_string()))?
            && dynamic.replace(entries).is_some()
        {
            return Err(invalid(
                path,
                "multiple PT_DYNAMIC segments are unsupported",
            ));
        }
    }
    let Some(dynamic) = dynamic else {
        return Ok(());
    };
    let end = dynamic
        .iter()
        .position(|entry| entry.d_tag(endian) == elf::DT_NULL)
        .ok_or_else(|| invalid(path, "unterminated ELF dynamic table"))?;
    let entries = &dynamic[..end];
    let field = |tag| {
        entries
            .iter()
            .find(|entry| entry.d_tag(endian) == tag)
            .map(|entry| entry.d_val(endian).into())
    };
    let needs_strings = entries.iter().any(|entry| {
        matches!(
            entry.d_tag(endian),
            elf::DT_NEEDED | elf::DT_RPATH | elf::DT_RUNPATH | elf::DT_AUXILIARY | elf::DT_FILTER
        )
    });
    if !needs_strings {
        reject_elf_loader_configuration(path, entries, endian)?;
        return Ok(());
    }
    let address =
        field(elf::DT_STRTAB).ok_or_else(|| invalid(path, "ELF dependencies lack DT_STRTAB"))?;
    let size =
        field(elf::DT_STRSZ).ok_or_else(|| invalid(path, "ELF dependencies lack DT_STRSZ"))?;
    let mut strings = None;
    for segment in segments {
        if segment.p_type(endian) == elf::PT_LOAD {
            let candidate = segment
                .data_range(endian, file.data(), address, size)
                .map_err(|()| invalid(path, "invalid ELF load segment"))?;
            if candidate.is_some() {
                strings = candidate;
                break;
            }
        }
    }
    let strings = strings.ok_or_else(|| invalid(path, "ELF string table is not file-backed"))?;
    let name = |entry: &Elf::Dyn| -> Result<&[u8], ImporterDependencyError> {
        let offset = usize::try_from(entry.d_val(endian).into())
            .map_err(|_| invalid(path, "ELF string offset overflow"))?;
        let rest = strings
            .get(offset..)
            .ok_or_else(|| invalid(path, "ELF string offset outside table"))?;
        let end = rest
            .iter()
            .position(|byte| *byte == 0)
            .ok_or_else(|| invalid(path, "unterminated ELF dependency string"))?;
        Ok(&rest[..end])
    };
    for entry in entries {
        if matches!(
            entry.d_tag(endian),
            elf::DT_NEEDED | elf::DT_AUXILIARY | elf::DT_FILTER
        ) {
            dependency(path, Platform::Elf, name(entry)?)?;
        }
    }
    reject_elf_loader_configuration(path, entries, endian)?;
    for entry in entries {
        if matches!(entry.d_tag(endian), elf::DT_RPATH | elf::DT_RUNPATH) {
            return Err(ImporterDependencyError::UnsupportedSearchPath {
                path: path.to_path_buf(),
                search_path: String::from_utf8_lossy(name(entry)?).into_owned(),
            });
        }
    }
    Ok(())
}

fn reject_elf_loader_configuration<Dynamic: Dyn>(
    path: &Path,
    entries: &[Dynamic],
    endian: Dynamic::Endian,
) -> Result<(), ImporterDependencyError> {
    if entries.iter().any(|entry| {
        matches!(
            entry.d_tag(endian),
            elf::DT_CONFIG | elf::DT_AUDIT | elf::DT_DEPAUDIT
        )
    }) {
        return Err(invalid(
            path,
            "ELF loader configuration and audit modules are unsupported; statically link private dependencies",
        ));
    }
    Ok(())
}

fn validate_macho<Mach: MachHeader>(
    path: &Path,
    file: &MachOFile<'_, Mach>,
    system_frameworks: bool,
) -> Result<(), ImporterDependencyError> {
    validate_imports(path, file, Platform::MachO { system_frameworks })?;
    let mut commands = file
        .macho_load_commands()
        .map_err(|error| invalid(path, error.to_string()))?;
    while let Some(command) = commands
        .next()
        .map_err(|error| invalid(path, error.to_string()))?
    {
        if command.cmd() == macho::LC_RPATH {
            let rpath: &macho::RpathCommand<Mach::Endian> = command
                .data()
                .map_err(|error| invalid(path, error.to_string()))?;
            let search_path = command
                .string(file.endian(), rpath.path)
                .map_err(|error| invalid(path, error.to_string()))?;
            return Err(ImporterDependencyError::UnsupportedSearchPath {
                path: path.to_path_buf(),
                search_path: String::from_utf8_lossy(search_path).into_owned(),
            });
        }
    }
    Ok(())
}

fn allowed_dependency(platform: Platform, name: &str) -> bool {
    match platform {
        Platform::Elf => matches!(
            name,
            "libc.so.6"
                | "libm.so.6"
                | "libdl.so.2"
                | "libpthread.so.0"
                | "librt.so.1"
                | "libutil.so.1"
                | "libresolv.so.2"
                | "libgcc_s.so.1"
                | "libstdc++.so.6"
                | "libatomic.so.1"
                | "ld-linux-x86-64.so.2"
                | "ld-linux-aarch64.so.1"
                | "ld-linux.so.2"
                | "ld-linux-armhf.so.3"
                | "ld-linux-arm.so.3"
                | "ld-linux-riscv64-lp64d.so.1"
                | "ld64.so.1"
                | "ld64.so.2"
                | "libc.musl-x86_64.so.1"
                | "libc.musl-aarch64.so.1"
                | "libc.musl-i386.so.1"
                | "libc.musl-armhf.so.1"
                | "libc.musl-arm.so.1"
                | "libc.musl-riscv64.so.1"
        ),
        Platform::MachO { system_frameworks } => {
            matches!(
                name,
                "/usr/lib/libSystem.B.dylib"
                    | "/usr/lib/libc++.1.dylib"
                    | "/usr/lib/libobjc.A.dylib"
                    | "/usr/lib/libiconv.2.dylib"
                    | "/usr/lib/libresolv.9.dylib"
            ) || (system_frameworks && is_system_framework(name))
        }
        Platform::Pe => matches!(
            name.to_ascii_lowercase().as_str(),
            "kernel32.dll"
                | "kernelbase.dll"
                | "ntdll.dll"
                | "advapi32.dll"
                | "bcrypt.dll"
                | "bcryptprimitives.dll"
                | "userenv.dll"
                | "ws2_32.dll"
                | "dbghelp.dll"
                | "msvcrt.dll"
                | "ucrtbase.dll"
                | "vcruntime140.dll"
                | "vcruntime140_1.dll"
                | "msvcp140.dll"
                | "ole32.dll"
                | "oleaut32.dll"
                | "shell32.dll"
                | "user32.dll"
                | "gdi32.dll"
                | "secur32.dll"
                | "crypt32.dll"
                | "api-ms-win-core-synch-l1-2-0.dll"
                | "api-ms-win-crt-runtime-l1-1-0.dll"
                | "api-ms-win-crt-heap-l1-1-0.dll"
                | "api-ms-win-crt-stdio-l1-1-0.dll"
                | "api-ms-win-crt-string-l1-1-0.dll"
                | "api-ms-win-crt-math-l1-1-0.dll"
                | "api-ms-win-crt-locale-l1-1-0.dll"
                | "api-ms-win-crt-convert-l1-1-0.dll"
                | "api-ms-win-crt-time-l1-1-0.dll"
                | "api-ms-win-crt-environment-l1-1-0.dll"
                | "api-ms-win-crt-filesystem-l1-1-0.dll"
                | "api-ms-win-crt-utility-l1-1-0.dll"
                | "api-ms-win-crt-process-l1-1-0.dll"
                | "api-ms-win-crt-conio-l1-1-0.dll"
                | "api-ms-win-crt-multibyte-l1-1-0.dll"
        ),
    }
}

/// Whether `name` is a library inside one of the system's public frameworks,
/// such as `/System/Library/Frameworks/Metal.framework/Versions/A/Metal`.
fn is_system_framework(name: &str) -> bool {
    name.strip_prefix("/System/Library/Frameworks/")
        .and_then(|rest| rest.split_once(".framework/"))
        .is_some_and(|(framework, _)| !framework.is_empty() && !framework.contains('/'))
        && !name.split('/').any(|part| part == "..")
}

#[cfg(test)]
#[path = "tests/importer_dependencies.rs"]
mod tests;
