use std::path::Path;

use crate::resolution::ResolvedEnginePackages;

const EDITOR_ENGINE_ASSEMBLY: &[u8] = b"Acacia.Engine";
const EDITOR_RELOAD_TYPE: &[u8] = b"ReloadBridge";
const METADATA_TABLE_COUNT: usize = 64;

/// The defines of an engine that holds the C# of every enabled package.
pub fn managed_engine_package_defines(packages: &ResolvedEnginePackages) -> String {
    managed_build_defines(Some(packages.enabled()), false)
}

/// The `AcaciaEnginePackageDefines` of a managed build, for the engine and the
/// scripts compiled against it alike. `packages` lists the engine packages
/// whose C# compiles in, behind `ACACIA_ENGINE_PACKAGE_FILTERED`; `None`
/// leaves every package's C# in. A dedicated server's build (`server`) adds
/// `ACACIA_SERVER`.
pub fn managed_build_defines(packages: Option<&[String]>, server: bool) -> String {
    let mut defines = Vec::new();
    if let Some(packages) = packages {
        defines.push("ACACIA_ENGINE_PACKAGE_FILTERED".to_string());
        defines.extend(packages.iter().map(|package| managed_engine_package_define(package)));
    }
    if server {
        defines.push("ACACIA_SERVER".to_string());
    }
    defines.join(";")
}

pub fn managed_engine_package_define(package: &str) -> String {
    let mut define = String::from("ACACIA_ENGINE_PACKAGE_");
    for ch in package.chars() {
        if ch.is_ascii_alphanumeric() {
            define.push(ch.to_ascii_uppercase());
        } else {
            define.push('_');
        }
    }
    define
}

pub fn is_editor_managed_engine_assembly(path: &Path) -> bool {
    std::fs::read(path)
        .ok()
        .is_some_and(|bytes| is_editor_managed_engine_bytes(&bytes))
}

fn is_editor_managed_engine_bytes(bytes: &[u8]) -> bool {
    let Some(metadata) = managed_metadata(bytes) else {
        return false;
    };
    let Some((tables, strings)) = metadata_streams(metadata) else {
        return false;
    };
    let Some(tables) = MetadataTables::parse(tables, strings) else {
        return false;
    };
    tables.has_assembly_name(EDITOR_ENGINE_ASSEMBLY) && tables.has_type(EDITOR_ENGINE_ASSEMBLY, EDITOR_RELOAD_TYPE)
}

fn managed_metadata(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.get(..2)? != b"MZ" {
        return None;
    }
    let pe = read_u32(bytes, 0x3c)?;
    if bytes.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }

    let section_count = read_u16(bytes, pe.checked_add(6)?)?;
    let optional_size = read_u16(bytes, pe.checked_add(20)?)?;
    let optional = pe.checked_add(24)?;
    let optional_end = optional.checked_add(optional_size)?;
    bytes.get(optional..optional_end)?;

    let (directory_count_offset, directories_offset) = match read_u16(bytes, optional)? {
        0x10b => (92usize, 96usize),
        0x20b => (108usize, 112usize),
        _ => return None,
    };
    let directory_count = read_u32(bytes, optional.checked_add(directory_count_offset)?)?;
    if directory_count <= 14 {
        return None;
    }
    let cli_directory = optional.checked_add(directories_offset)?.checked_add(14 * 8)?;
    if cli_directory.checked_add(8)? > optional_end {
        return None;
    }
    let cli_rva = read_u32(bytes, cli_directory)?;
    let cli_size = read_u32(bytes, cli_directory.checked_add(4)?)?;
    if cli_rva == 0 || cli_size < 72 {
        return None;
    }

    let sections = optional_end;
    let cli = rva_file_range(bytes, sections, section_count, cli_rva, 72)?;
    if read_u32(cli, 0)? < 72 {
        return None;
    }
    let metadata_rva = read_u32(cli, 8)?;
    let metadata_size = read_u32(cli, 12)?;
    if metadata_rva == 0 || metadata_size == 0 {
        return None;
    }
    rva_file_range(bytes, sections, section_count, metadata_rva, metadata_size)
}

fn rva_file_range(bytes: &[u8], sections: usize, section_count: usize, rva: usize, size: usize) -> Option<&[u8]> {
    for index in 0..section_count {
        let section = sections.checked_add(index.checked_mul(40)?)?;
        bytes.get(section..section.checked_add(40)?)?;
        let virtual_size = read_u32(bytes, section.checked_add(8)?)?;
        let virtual_address = read_u32(bytes, section.checked_add(12)?)?;
        let raw_size = read_u32(bytes, section.checked_add(16)?)?;
        let raw_offset = read_u32(bytes, section.checked_add(20)?)?;
        let mapped_size = virtual_size.max(raw_size);
        let Some(delta) = rva.checked_sub(virtual_address) else {
            continue;
        };
        if delta >= mapped_size || delta.checked_add(size)? > raw_size {
            continue;
        }
        let start = raw_offset.checked_add(delta)?;
        return bytes.get(start..start.checked_add(size)?);
    }
    None
}

fn metadata_streams(metadata: &[u8]) -> Option<(&[u8], &[u8])> {
    if metadata.get(..4)? != b"BSJB" {
        return None;
    }
    let version_length = read_u32(metadata, 12)?;
    let mut cursor = align_to_four(16usize.checked_add(version_length)?)?;
    metadata.get(cursor..cursor.checked_add(4)?)?;
    let stream_count = read_u16(metadata, cursor.checked_add(2)?)?;
    cursor = cursor.checked_add(4)?;

    let mut tables = None;
    let mut strings = None;
    for _ in 0..stream_count {
        let stream_offset = read_u32(metadata, cursor)?;
        let stream_size = read_u32(metadata, cursor.checked_add(4)?)?;
        let name_start = cursor.checked_add(8)?;
        let name_tail = metadata.get(name_start..)?;
        let name_length = name_tail.iter().position(|byte| *byte == 0)?;
        let name = name_tail.get(..name_length)?;
        let header_size = align_to_four(8usize.checked_add(name_length)?.checked_add(1)?)?;
        cursor = cursor.checked_add(header_size)?;
        metadata.get(..cursor)?;

        let stream = metadata.get(stream_offset..stream_offset.checked_add(stream_size)?)?;
        match name {
            b"#~" | b"#-" if tables.is_none() => tables = Some(stream),
            b"#Strings" if strings.is_none() => strings = Some(stream),
            b"#~" | b"#-" | b"#Strings" => return None,
            _ => {}
        }
    }
    Some((tables?, strings?))
}

struct MetadataTables<'a> {
    bytes: &'a [u8],
    strings: &'a [u8],
    rows: [usize; METADATA_TABLE_COUNT],
    data_offset: usize,
    string_index_size: usize,
    guid_index_size: usize,
    blob_index_size: usize,
}

impl<'a> MetadataTables<'a> {
    fn parse(bytes: &'a [u8], strings: &'a [u8]) -> Option<Self> {
        if read_u32(bytes, 0)? != 0 {
            return None;
        }
        let heap_sizes = *bytes.get(6)?;
        let valid = read_u64(bytes, 8)?;
        if valid >> 45 != 0 {
            return None;
        }

        let mut rows = [0usize; METADATA_TABLE_COUNT];
        let mut cursor = 24usize;
        for (table, row_count) in rows.iter_mut().enumerate() {
            if valid & (1u64 << table) != 0 {
                *row_count = read_u32(bytes, cursor)?;
                cursor = cursor.checked_add(4)?;
            }
        }

        let tables = Self {
            bytes,
            strings,
            rows,
            data_offset: cursor,
            string_index_size: heap_index_size(heap_sizes, 0),
            guid_index_size: heap_index_size(heap_sizes, 1),
            blob_index_size: heap_index_size(heap_sizes, 2),
        };
        tables.table_range(2)?;
        tables.table_range(32)?;
        Some(tables)
    }

    fn has_type(&self, namespace: &[u8], name: &[u8]) -> bool {
        let Some(rows) = self.table_range(2) else {
            return false;
        };
        let Some(row_size) = self.row_size(2) else {
            return false;
        };
        rows.chunks_exact(row_size).any(|row| {
            let name_index = read_index(row, 4, self.string_index_size);
            let namespace_offset = 4usize.checked_add(self.string_index_size);
            let namespace_index = namespace_offset.and_then(|offset| read_index(row, offset, self.string_index_size));
            name_index
                .and_then(|index| heap_string(self.strings, index))
                .is_some_and(|actual| actual == name)
                && namespace_index
                    .and_then(|index| heap_string(self.strings, index))
                    .is_some_and(|actual| actual == namespace)
        })
    }

    fn has_assembly_name(&self, name: &[u8]) -> bool {
        if self.rows[32] != 1 {
            return false;
        }
        let Some(row) = self.table_range(32) else {
            return false;
        };
        let Some(name_offset) = 16usize.checked_add(self.blob_index_size) else {
            return false;
        };
        read_index(row, name_offset, self.string_index_size)
            .and_then(|index| heap_string(self.strings, index))
            .is_some_and(|actual| actual == name)
    }

    fn table_range(&self, table: usize) -> Option<&'a [u8]> {
        let mut offset = self.data_offset;
        for previous in 0..table {
            let size = self.row_size(previous)?.checked_mul(self.rows[previous])?;
            offset = offset.checked_add(size)?;
        }
        let size = self.row_size(table)?.checked_mul(self.rows[table])?;
        self.bytes.get(offset..offset.checked_add(size)?)
    }

    fn row_size(&self, table: usize) -> Option<usize> {
        let string = self.string_index_size;
        let guid = self.guid_index_size;
        let blob = self.blob_index_size;
        let table_index = |id| table_index_size(&self.rows, id);
        let coded = |ids: &[usize], tag_bits| coded_index_size(&self.rows, ids, tag_bits);
        Some(match table {
            0 => 2 + string + 3 * guid,
            1 => coded(&[0, 26, 35, 1], 2) + 2 * string,
            2 => 4 + 2 * string + coded(&[2, 1, 27], 2) + table_index(4) + table_index(6),
            3 => table_index(4),
            4 => 2 + string + blob,
            5 => table_index(6),
            6 => 8 + string + blob + table_index(8),
            7 => table_index(8),
            8 => 4 + string,
            9 => table_index(2) + coded(&[2, 1, 27], 2),
            10 => coded(&[2, 1, 26, 6, 27], 3) + string + blob,
            11 => 2 + coded(&[4, 8, 23], 2) + blob,
            12 => {
                coded(
                    &[
                        6, 4, 1, 2, 8, 9, 10, 0, 14, 23, 20, 17, 26, 27, 32, 35, 38, 39, 40, 42, 44, 43,
                    ],
                    5,
                ) + coded(&[6, 10], 3)
                    + blob
            }
            13 => coded(&[4, 8], 1) + blob,
            14 => 2 + coded(&[2, 6, 32], 2) + blob,
            15 => 6 + table_index(2),
            16 => 4 + table_index(4),
            17 => blob,
            18 => table_index(2) + table_index(20),
            19 => table_index(20),
            20 => 2 + string + coded(&[2, 1, 27], 2),
            21 => table_index(2) + table_index(23),
            22 => table_index(23),
            23 => 2 + string + blob,
            24 => 2 + table_index(6) + coded(&[20, 23], 1),
            25 => table_index(2) + 2 * coded(&[6, 10], 1),
            26 => string,
            27 => blob,
            28 => 2 + coded(&[4, 6], 1) + string + table_index(26),
            29 => 4 + table_index(4),
            30 => 8,
            31 => 4,
            32 => 16 + blob + 2 * string,
            _ => return None,
        })
    }
}

fn heap_index_size(heap_sizes: u8, bit: u8) -> usize {
    if heap_sizes & (1 << bit) == 0 { 2 } else { 4 }
}

fn table_index_size(rows: &[usize; METADATA_TABLE_COUNT], table: usize) -> usize {
    if rows[table] < 1 << 16 { 2 } else { 4 }
}

fn coded_index_size(rows: &[usize; METADATA_TABLE_COUNT], tables: &[usize], tag_bits: u32) -> usize {
    let limit = 1usize << (16 - tag_bits);
    if tables.iter().all(|table| rows[*table] < limit) {
        2
    } else {
        4
    }
}

fn heap_string(heap: &[u8], index: usize) -> Option<&[u8]> {
    let tail = heap.get(index..)?;
    let length = tail.iter().position(|byte| *byte == 0)?;
    tail.get(..length)
}

fn read_index(bytes: &[u8], offset: usize, size: usize) -> Option<usize> {
    match size {
        2 => read_u16(bytes, offset),
        4 => read_u32(bytes, offset),
        _ => None,
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<usize> {
    let bytes: [u8; 2] = bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(usize::from(u16::from_le_bytes(bytes)))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<usize> {
    let bytes: [u8; 4] = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(bytes)).ok()
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    let bytes: [u8; 8] = bytes.get(offset..offset.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}

fn align_to_four(value: usize) -> Option<usize> {
    value.checked_add(3).map(|value| value & !3)
}

#[cfg(test)]
#[path = "tests/managed/mod.rs"]
mod tests;
