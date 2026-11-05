mod dynamic;

use self::dynamic::preflight_dynamic_tables;

const ELF_HEADER_BYTES: usize = 64;
const ELF64_PROGRAM_HEADER_BYTES: u64 = 56;
const ELF64_SECTION_HEADER_BYTES: u64 = 64;
const ELF64_SYMBOL_BYTES: u64 = 24;
const ELF64_DYNAMIC_BYTES: u64 = 16;
const ELF64_REL_BYTES: u64 = 16;
const ELF64_RELA_BYTES: u64 = 24;

const MAX_ELF_FILE_BYTES: usize = 256 * 1024 * 1024;
const MAX_ELF_PROGRAM_HEADERS: u64 = 256;
const MAX_ELF_SECTION_HEADERS: u64 = 8_192;
const MAX_ELF_SECTION_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ELF_STRING_TABLE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ELF_DYNAMIC_ENTRIES: u64 = 65_536;
const MAX_ELF_SYMBOLS: u64 = 1_048_576;
const MAX_ELF_RELOCATIONS: u64 = 1_048_576;
const MAX_ELF_HASH_BUCKETS: u64 = 1_048_576;
const MAX_ELF_HASH_TABLE_BYTES: u64 = 16 * 1024 * 1024;

const ET_DYN: u16 = 3;
const EM_AARCH64: u16 = 183;
const PT_DYNAMIC: u32 = 2;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_RELA: u32 = 4;
const SHT_NOBITS: u32 = 8;
const SHT_REL: u32 = 9;
const SHT_DYNSYM: u32 = 11;

#[derive(Clone, Copy)]
struct ProgramHeader {
    kind: u32,
    file_offset: u64,
    virtual_address: u64,
    file_size: u64,
    memory_size: u64,
}

pub(super) fn preflight_aarch64_elf(bytes: &[u8], label: &str) -> Result<(), String> {
    require_file_size(bytes.len(), label)?;
    require_target_header(bytes, label)?;

    let program_offset = read_u64(bytes, 32, label, "program-header offset")?;
    let section_offset = read_u64(bytes, 40, label, "section-header offset")?;
    let header_size = read_u16(bytes, 52, label, "ELF header size")?;
    let program_entry_size = u64::from(read_u16(bytes, 54, label, "program-header entry size")?);
    let program_count = u64::from(read_u16(bytes, 56, label, "program-header count")?);
    let section_entry_size = u64::from(read_u16(bytes, 58, label, "section-header entry size")?);
    let section_count = u64::from(read_u16(bytes, 60, label, "section-header count")?);

    if usize::from(header_size) != ELF_HEADER_BYTES {
        return Err(format!(
            "{label} ELF header size {header_size} is not the reviewed {ELF_HEADER_BYTES} bytes"
        ));
    }
    require_count(
        program_count,
        MAX_ELF_PROGRAM_HEADERS,
        label,
        "program-header",
    )?;
    require_count(
        section_count,
        MAX_ELF_SECTION_HEADERS,
        label,
        "section-header",
    )?;
    require_exact_entry_size(
        program_count,
        program_entry_size,
        ELF64_PROGRAM_HEADER_BYTES,
        label,
        "program-header",
    )?;
    require_exact_entry_size(
        section_count,
        section_entry_size,
        ELF64_SECTION_HEADER_BYTES,
        label,
        "section-header",
    )?;

    let program_range = checked_table_range(
        program_offset,
        program_entry_size,
        program_count,
        bytes.len(),
        label,
        "program-header",
    )?;
    let section_range = checked_table_range(
        section_offset,
        section_entry_size,
        section_count,
        bytes.len(),
        label,
        "section-header",
    )?;
    let program_headers = read_program_headers(bytes, program_range.0, program_count, label)?;
    preflight_sections(bytes, section_range.0, section_count, label)?;
    preflight_dynamic_tables(bytes, &program_headers, label)
}

fn require_file_size(byte_length: usize, label: &str) -> Result<(), String> {
    if byte_length > MAX_ELF_FILE_BYTES {
        return Err(format!(
            "{label} is {byte_length} bytes, exceeding the \
             {MAX_ELF_FILE_BYTES}-byte ELF parser limit"
        ));
    }
    Ok(())
}

fn require_target_header(bytes: &[u8], label: &str) -> Result<(), String> {
    if bytes.len() < ELF_HEADER_BYTES || bytes.get(..4) != Some(b"\x7fELF") {
        return Err(format!(
            "{label} is not a parseable ELF object: truncated or invalid ELF64 header"
        ));
    }
    if bytes[4] != 2
        || bytes[5] != 1
        || read_u16(bytes, 16, label, "object type")? != ET_DYN
        || read_u16(bytes, 18, label, "machine")? != EM_AARCH64
    {
        return Err(format!(
            "{label} is not a little-endian ELF64 AArch64 dynamic object"
        ));
    }
    Ok(())
}

fn require_count(observed: u64, maximum: u64, label: &str, table: &str) -> Result<(), String> {
    if observed > maximum {
        return Err(format!(
            "{label} {table} count {observed} exceeds the {maximum}-entry parser limit"
        ));
    }
    Ok(())
}

fn require_exact_entry_size(
    count: u64,
    observed: u64,
    expected: u64,
    label: &str,
    table: &str,
) -> Result<(), String> {
    if count > 0 && observed != expected {
        return Err(format!(
            "{label} {table} entry size {observed} is not {expected} bytes"
        ));
    }
    Ok(())
}

fn checked_table_range(
    offset: u64,
    entry_size: u64,
    count: u64,
    file_length: usize,
    label: &str,
    table: &str,
) -> Result<(usize, usize), String> {
    if count == 0 {
        return Ok((0, 0));
    }
    let byte_length = entry_size
        .checked_mul(count)
        .ok_or_else(|| format!("{label} {table} byte length overflows u64"))?;
    checked_file_range(offset, byte_length, file_length, label, table)
}

fn checked_file_range(
    offset: u64,
    byte_length: u64,
    file_length: usize,
    label: &str,
    table: &str,
) -> Result<(usize, usize), String> {
    let end = offset
        .checked_add(byte_length)
        .ok_or_else(|| format!("{label} {table} file range overflows u64"))?;
    let file_length = u64::try_from(file_length)
        .map_err(|_| format!("{label} file length does not fit ELF64"))?;
    if end > file_length {
        return Err(format!(
            "{label} {table} file range extends past the object bytes"
        ));
    }
    let offset = usize::try_from(offset)
        .map_err(|_| format!("{label} {table} offset does not fit this host"))?;
    let end =
        usize::try_from(end).map_err(|_| format!("{label} {table} end does not fit this host"))?;
    Ok((offset, end))
}

fn read_program_headers(
    bytes: &[u8],
    table_offset: usize,
    count: u64,
    label: &str,
) -> Result<Vec<ProgramHeader>, String> {
    let capacity = usize::try_from(count)
        .map_err(|_| format!("{label} program-header count does not fit this host"))?;
    let mut headers = Vec::with_capacity(capacity);
    for index in 0..count {
        let relative = index
            .checked_mul(ELF64_PROGRAM_HEADER_BYTES)
            .ok_or_else(|| format!("{label} program-header offset overflows u64"))?;
        let offset = table_offset
            .checked_add(
                usize::try_from(relative)
                    .map_err(|_| format!("{label} program-header offset does not fit this host"))?,
            )
            .ok_or_else(|| format!("{label} program-header offset overflows usize"))?;
        let header = ProgramHeader {
            kind: read_u32(bytes, offset, label, "program-header type")?,
            file_offset: read_u64(bytes, offset + 8, label, "program-header file offset")?,
            virtual_address: read_u64(bytes, offset + 16, label, "program-header virtual address")?,
            file_size: read_u64(bytes, offset + 32, label, "program-header file size")?,
            memory_size: read_u64(bytes, offset + 40, label, "program-header memory size")?,
        };
        if header.file_size > 0 {
            checked_file_range(
                header.file_offset,
                header.file_size,
                bytes.len(),
                label,
                "program segment",
            )?;
        }
        if header.kind == PT_DYNAMIC {
            require_table_bytes(
                header.file_size,
                ELF64_DYNAMIC_BYTES
                    .checked_mul(MAX_ELF_DYNAMIC_ENTRIES)
                    .expect("reviewed dynamic-table limit fits u64"),
                label,
                "dynamic table",
            )?;
            if !header.file_size.is_multiple_of(ELF64_DYNAMIC_BYTES) {
                return Err(format!(
                    "{label} dynamic table byte length is not divisible by \
                     {ELF64_DYNAMIC_BYTES}"
                ));
            }
        }
        headers.push(header);
    }
    Ok(headers)
}

fn preflight_sections(
    bytes: &[u8],
    table_offset: usize,
    count: u64,
    label: &str,
) -> Result<(), String> {
    let mut symbol_count = 0_u64;
    let mut relocation_count = 0_u64;
    for index in 0..count {
        let relative = index
            .checked_mul(ELF64_SECTION_HEADER_BYTES)
            .ok_or_else(|| format!("{label} section-header offset overflows u64"))?;
        let offset = table_offset
            .checked_add(
                usize::try_from(relative)
                    .map_err(|_| format!("{label} section-header offset does not fit this host"))?,
            )
            .ok_or_else(|| format!("{label} section-header offset overflows usize"))?;
        let section_kind = read_u32(bytes, offset + 4, label, "section type")?;
        let section_offset = read_u64(bytes, offset + 24, label, "section file offset")?;
        let section_size = read_u64(bytes, offset + 32, label, "section byte length")?;
        let entry_size = read_u64(bytes, offset + 56, label, "section entry size")?;
        require_table_bytes(section_size, MAX_ELF_SECTION_BYTES, label, "section")?;
        if section_kind != SHT_NOBITS && section_size > 0 {
            checked_file_range(section_offset, section_size, bytes.len(), label, "section")?;
        }
        if section_kind == SHT_STRTAB {
            require_table_bytes(
                section_size,
                MAX_ELF_STRING_TABLE_BYTES,
                label,
                "string table",
            )?;
        }
        if matches!(section_kind, SHT_SYMTAB | SHT_DYNSYM) {
            require_exact_entry_size(
                u64::from(section_size > 0),
                entry_size,
                ELF64_SYMBOL_BYTES,
                label,
                "symbol-table",
            )?;
            let count = section_size / ELF64_SYMBOL_BYTES;
            require_count(count, MAX_ELF_SYMBOLS, label, "symbol")?;
            symbol_count = symbol_count
                .checked_add(count)
                .ok_or_else(|| format!("{label} aggregate symbol count overflows u64"))?;
            require_count(symbol_count, MAX_ELF_SYMBOLS, label, "aggregate symbol")?;
        }
        if matches!(section_kind, SHT_REL | SHT_RELA) {
            let expected = if section_kind == SHT_RELA {
                ELF64_RELA_BYTES
            } else {
                ELF64_REL_BYTES
            };
            require_exact_entry_size(
                u64::from(section_size > 0),
                entry_size,
                expected,
                label,
                "relocation-table",
            )?;
            let count = section_size / expected;
            require_count(count, MAX_ELF_RELOCATIONS, label, "relocation")?;
            relocation_count = relocation_count
                .checked_add(count)
                .ok_or_else(|| format!("{label} aggregate relocation count overflows u64"))?;
            require_count(
                relocation_count,
                MAX_ELF_RELOCATIONS,
                label,
                "aggregate relocation",
            )?;
        }
    }
    Ok(())
}

fn require_table_bytes(
    observed: u64,
    maximum: u64,
    label: &str,
    table: &str,
) -> Result<(), String> {
    if observed > maximum {
        return Err(format!(
            "{label} {table} is {observed} bytes, exceeding the {maximum}-byte parser limit"
        ));
    }
    Ok(())
}

fn read_u16(bytes: &[u8], offset: usize, label: &str, field: &str) -> Result<u16, String> {
    let raw = bytes
        .get(
            offset
                ..offset
                    .checked_add(2)
                    .ok_or_else(|| format!("{label} {field} offset overflows usize"))?,
        )
        .ok_or_else(|| format!("{label} has a truncated {field}"))?;
    Ok(u16::from_le_bytes([raw[0], raw[1]]))
}

fn read_u32(bytes: &[u8], offset: usize, label: &str, field: &str) -> Result<u32, String> {
    let raw = bytes
        .get(
            offset
                ..offset
                    .checked_add(4)
                    .ok_or_else(|| format!("{label} {field} offset overflows usize"))?,
        )
        .ok_or_else(|| format!("{label} has a truncated {field}"))?;
    Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

fn read_u64(bytes: &[u8], offset: usize, label: &str, field: &str) -> Result<u64, String> {
    let raw = bytes
        .get(
            offset
                ..offset
                    .checked_add(8)
                    .ok_or_else(|| format!("{label} {field} offset overflows usize"))?,
        )
        .ok_or_else(|| format!("{label} has a truncated {field}"))?;
    Ok(u64::from_le_bytes([
        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u64(bytes: &mut [u8], offset: usize, value: u64) {
        bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn target_header(byte_length: usize) -> Vec<u8> {
        let mut bytes = vec![0_u8; byte_length.max(ELF_HEADER_BYTES)];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2;
        bytes[5] = 1;
        bytes[6] = 1;
        write_u16(&mut bytes, 16, ET_DYN);
        write_u16(&mut bytes, 18, EM_AARCH64);
        write_u16(&mut bytes, 52, ELF_HEADER_BYTES as u16);
        bytes
    }

    #[test]
    fn elf_file_and_table_values_are_bounded_at_exact_limits() {
        require_file_size(MAX_ELF_FILE_BYTES, "control").unwrap();
        assert!(
            require_file_size(MAX_ELF_FILE_BYTES + 1, "control")
                .unwrap_err()
                .contains("ELF parser limit")
        );
        require_count(MAX_ELF_SYMBOLS, MAX_ELF_SYMBOLS, "control", "symbol").unwrap();
        assert!(
            require_count(MAX_ELF_SYMBOLS + 1, MAX_ELF_SYMBOLS, "control", "symbol",)
                .unwrap_err()
                .contains("symbol count")
        );
        require_table_bytes(
            MAX_ELF_SECTION_BYTES,
            MAX_ELF_SECTION_BYTES,
            "control",
            "section",
        )
        .unwrap();
        assert!(
            require_table_bytes(
                MAX_ELF_SECTION_BYTES + 1,
                MAX_ELF_SECTION_BYTES,
                "control",
                "section",
            )
            .unwrap_err()
            .contains("section is")
        );
    }

    #[test]
    fn elf_program_header_count_is_bounded_before_goblin() {
        let table_bytes =
            usize::try_from(MAX_ELF_PROGRAM_HEADERS * ELF64_PROGRAM_HEADER_BYTES).unwrap();
        let mut at_limit = target_header(ELF_HEADER_BYTES + table_bytes);
        write_u64(&mut at_limit, 32, ELF_HEADER_BYTES as u64);
        write_u16(&mut at_limit, 54, ELF64_PROGRAM_HEADER_BYTES as u16);
        write_u16(&mut at_limit, 56, MAX_ELF_PROGRAM_HEADERS as u16);
        preflight_aarch64_elf(&at_limit, "control").unwrap();

        let mut over_limit = at_limit;
        write_u16(
            &mut over_limit,
            56,
            u16::try_from(MAX_ELF_PROGRAM_HEADERS + 1).unwrap(),
        );
        assert!(
            preflight_aarch64_elf(&over_limit, "control")
                .unwrap_err()
                .contains("program-header count 257")
        );
    }

    #[test]
    fn elf_section_header_count_is_bounded_before_goblin() {
        let table_bytes =
            usize::try_from(MAX_ELF_SECTION_HEADERS * ELF64_SECTION_HEADER_BYTES).unwrap();
        let mut at_limit = target_header(ELF_HEADER_BYTES + table_bytes);
        write_u64(&mut at_limit, 40, ELF_HEADER_BYTES as u64);
        write_u16(&mut at_limit, 58, ELF64_SECTION_HEADER_BYTES as u16);
        write_u16(&mut at_limit, 60, MAX_ELF_SECTION_HEADERS as u16);
        preflight_aarch64_elf(&at_limit, "control").unwrap();

        let mut over_limit = at_limit;
        write_u16(
            &mut over_limit,
            60,
            u16::try_from(MAX_ELF_SECTION_HEADERS + 1).unwrap(),
        );
        assert!(
            preflight_aarch64_elf(&over_limit, "control")
                .unwrap_err()
                .contains("section-header count 8193")
        );
    }
}
