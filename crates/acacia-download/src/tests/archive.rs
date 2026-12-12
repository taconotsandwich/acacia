use std::io::Write;
use std::path::Path;

use super::{ArchiveFormat, extract, validate_relative_path};

#[test]
fn archive_paths_cannot_escape_the_temporary_install() {
    assert!(validate_relative_path(Path::new("sdk/10.0.403/dotnet.dll")).is_ok());
    assert!(validate_relative_path(Path::new("./sdk/10.0.403/dotnet.dll")).is_ok());
    assert!(validate_relative_path(Path::new(".")).is_ok());
    for path in ["../dotnet", "/tmp/dotnet", "sdk/../dotnet.dll"] {
        assert!(validate_relative_path(Path::new(path)).is_err(), "accepted {path}");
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
