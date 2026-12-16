use std::error::Error;
use std::io::Write;
use std::path::Path;

use super::{ArchiveFormat, extract, validate_relative_path};
use crate::{ArchiveError, DownloadError};

#[test]
fn archive_paths_cannot_escape_the_temporary_install() {
    assert!(validate_relative_path(Path::new("sdk/10.0.403/dotnet.dll")).is_ok());
    assert!(validate_relative_path(Path::new("./sdk/10.0.403/dotnet.dll")).is_ok());
    assert!(validate_relative_path(Path::new(".")).is_ok());
    for path in ["../dotnet", "/tmp/dotnet", "sdk/../dotnet.dll"] {
        let error = validate_relative_path(Path::new(path)).expect_err("must reject escaping path");
        assert!(
            matches!(
                &error,
                DownloadError::Archive(ArchiveError::UnconfinedEntryPath { path: rejected })
                    if rejected == Path::new(path)
            ),
            "{error:?}"
        );
    }
}

#[test]
fn tar_gz_extraction_materializes_only_confined_regular_files() {
    let temporary = tempfile::tempdir().unwrap();
    let archive_path = temporary.path().join("sdk.tar.gz");
    let output = temporary.path().join("tar-output");
    std::fs::create_dir(&output).unwrap();
    let encoder = flate2::write::GzEncoder::new(
        std::fs::File::create(&archive_path).unwrap(),
        flate2::Compression::default(),
    );
    let mut builder = tar::Builder::new(encoder);
    append_tar_file(&mut builder, "dotnet", b"dotnet");
    append_tar_file(&mut builder, "sdk/10.0.403/dotnet.dll", b"sdk");
    let encoder = builder.into_inner().unwrap();
    encoder.finish().unwrap();

    extract(&archive_path, ArchiveFormat::TarGz, &output, &Default::default()).unwrap();

    assert_eq!(std::fs::read(output.join("dotnet")).unwrap(), b"dotnet");
    assert_eq!(std::fs::read(output.join("sdk/10.0.403/dotnet.dll")).unwrap(), b"sdk");
}

#[test]
fn zip_extraction_materializes_only_confined_regular_files() {
    let temporary = tempfile::tempdir().unwrap();
    let archive_path = temporary.path().join("sdk.zip");
    let output = temporary.path().join("zip-output");
    std::fs::create_dir(&output).unwrap();
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive_path).unwrap());
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    writer.start_file("dotnet.exe", options).unwrap();
    writer.write_all(b"dotnet").unwrap();
    writer.start_file("sdk/10.0.403/dotnet.dll", options).unwrap();
    writer.write_all(b"sdk").unwrap();
    writer.finish().unwrap();

    extract(&archive_path, ArchiveFormat::Zip, &output, &Default::default()).unwrap();

    assert_eq!(std::fs::read(output.join("dotnet.exe")).unwrap(), b"dotnet");
    assert_eq!(std::fs::read(output.join("sdk/10.0.403/dotnet.dll")).unwrap(), b"sdk");
}

fn append_tar_file(builder: &mut tar::Builder<flate2::write::GzEncoder<std::fs::File>>, path: &str, bytes: &[u8]) {
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o755);
    header.set_size(bytes.len() as u64);
    header.set_cksum();
    builder.append_data(&mut header, path, bytes).unwrap();
}

#[test]
fn tar_gz_traversal_entry_is_rejected_without_creating_escape() {
    let temporary = tempfile::tempdir().unwrap();
    let outside = temporary.path().join("escaped.txt");
    let staging = temporary.path().join("staging");
    std::fs::create_dir(&staging).unwrap();
    let archive_path = temporary.path().join("traversal.tar.gz");

    // Craft a raw ustar header whose path escapes staging; tar::Builder refuses `..`.
    let mut header = [0_u8; 512];
    let escape_path = b"../escaped.txt";
    header[..escape_path.len()].copy_from_slice(escape_path);
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(b"00000000003\0");
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let checksum: u64 = header.iter().map(|b| u64::from(*b)).sum();
    header[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
    let mut payload = [0_u8; 512];
    payload[..3].copy_from_slice(b"bad");

    let mut encoder = flate2::write::GzEncoder::new(
        std::fs::File::create(&archive_path).unwrap(),
        flate2::Compression::default(),
    );
    encoder.write_all(&header).unwrap();
    encoder.write_all(&payload).unwrap();
    encoder.write_all(&[0_u8; 1024]).unwrap();
    encoder.finish().unwrap();

    let error = extract(&archive_path, ArchiveFormat::TarGz, &staging, &Default::default()).unwrap_err();
    assert!(
        matches!(
            &error,
            DownloadError::Archive(ArchiveError::UnconfinedEntryPath { path })
                if path == Path::new("../escaped.txt")
        ),
        "{error:?}"
    );
    assert!(error.source().is_some());
    assert!(!outside.exists(), "traversal entry must never write outside staging");
    assert_eq!(std::fs::read_dir(&staging).unwrap().count(), 0);
}

#[test]
fn corrupt_archives_preserve_typed_decoder_sources() {
    let temporary = tempfile::tempdir().unwrap();
    let bad_zip = temporary.path().join("corrupt.zip");
    std::fs::write(&bad_zip, b"not a zip archive").unwrap();
    let zip_error = extract(&bad_zip, ArchiveFormat::Zip, temporary.path(), &Default::default()).unwrap_err();
    assert!(
        matches!(&zip_error, DownloadError::Archive(ArchiveError::Zip(_))),
        "{zip_error:?}"
    );
    let archive_source = zip_error.source().expect("ArchiveError source");
    assert!(
        archive_source
            .source()
            .and_then(|source| source.downcast_ref::<zip::result::ZipError>())
            .is_some(),
        "ZipError source"
    );

    let bad_tar = temporary.path().join("corrupt.tar.gz");
    std::fs::write(&bad_tar, b"not a gzip stream").unwrap();
    let tar_error = extract(&bad_tar, ArchiveFormat::TarGz, temporary.path(), &Default::default()).unwrap_err();
    assert!(
        matches!(&tar_error, DownloadError::Archive(ArchiveError::Tar(_))),
        "{tar_error:?}"
    );
    let archive_source = tar_error.source().expect("ArchiveError source");
    assert!(
        archive_source
            .source()
            .and_then(|source| source.downcast_ref::<std::io::Error>())
            .is_some(),
        "io::Error source"
    );
}
