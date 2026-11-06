use super::*;

const PT_LOAD: u32 = 1;
const DT_NULL: u64 = 0;
const DT_PLTRELSZ: u64 = 2;
const DT_HASH: u64 = 4;
const DT_STRTAB: u64 = 5;
const DT_SYMTAB: u64 = 6;
const DT_RELA: u64 = 7;
const DT_RELASZ: u64 = 8;
const DT_RELAENT: u64 = 9;
const DT_STRSZ: u64 = 10;
const DT_SYMENT: u64 = 11;
const DT_REL: u64 = 17;
const DT_RELSZ: u64 = 18;
const DT_RELENT: u64 = 19;
const DT_PLTREL: u64 = 20;
const DT_JMPREL: u64 = 23;
const DT_GNU_HASH: u64 = 0x6fff_fef5;

#[derive(Default)]
struct DynamicInfo {
    hash: Option<u64>,
    gnu_hash: Option<u64>,
    string_table: Option<u64>,
    string_table_size: u64,
    symbol_table: Option<u64>,
    symbol_entry_size: u64,
    rela: Option<u64>,
    rela_size: u64,
    rela_entry_size: u64,
    rel: Option<u64>,
    rel_size: u64,
    rel_entry_size: u64,
    jump_relocations: Option<u64>,
    jump_relocations_size: u64,
    jump_relocation_kind: u64,
}

pub(super) fn preflight_dynamic_tables(
    bytes: &[u8],
    program_headers: &[ProgramHeader],
    label: &str,
) -> Result<(), String> {
    let Some(dynamic) = program_headers
        .iter()
        .find(|header| header.kind == PT_DYNAMIC)
    else {
        return Ok(());
    };
    let info = read_dynamic_info(bytes, dynamic, label)?;

    if info.string_table_size > 0 {
        require_table_bytes(
            info.string_table_size,
            MAX_ELF_STRING_TABLE_BYTES,
            label,
            "dynamic string table",
        )?;
        let offset = virtual_to_file_offset(
            program_headers,
            info.string_table
                .ok_or_else(|| format!("{label} dynamic string-table size has no table address"))?,
        )
        .ok_or_else(|| format!("{label} dynamic string table is not mapped by a load segment"))?;
        checked_file_range(
            offset,
            info.string_table_size,
            bytes.len(),
            label,
            "dynamic string table",
        )?;
    }

    let hash_symbols = if let Some(address) = info.gnu_hash {
        preflight_gnu_hash(bytes, program_headers, address, label)?
    } else if let Some(address) = info.hash {
        preflight_sysv_hash(bytes, program_headers, address, label)?
    } else {
        0
    };
    let relocation_symbol = preflight_dynamic_relocations(bytes, program_headers, &info, label)?;
    let symbol_count = hash_symbols.max(relocation_symbol);
    require_count(symbol_count, MAX_ELF_SYMBOLS, label, "dynamic symbol")?;
    if symbol_count > 0 {
        if !matches!(info.symbol_entry_size, 0 | ELF64_SYMBOL_BYTES) {
            return Err(format!(
                "{label} dynamic symbol entry size {} is not {ELF64_SYMBOL_BYTES} bytes",
                info.symbol_entry_size
            ));
        }
        let offset = match info.symbol_table {
            Some(address) => virtual_to_file_offset(program_headers, address).ok_or_else(|| {
                format!("{label} dynamic symbol table is not mapped by a load segment")
            })?,
            None => 0,
        };
        let byte_length = symbol_count
            .checked_mul(ELF64_SYMBOL_BYTES)
            .ok_or_else(|| format!("{label} dynamic symbol table byte length overflows u64"))?;
        checked_file_range(
            offset,
            byte_length,
            bytes.len(),
            label,
            "dynamic symbol table",
        )?;
    }
    Ok(())
}

fn read_dynamic_info(
    bytes: &[u8],
    dynamic: &ProgramHeader,
    label: &str,
) -> Result<DynamicInfo, String> {
    let entries = dynamic.file_size / ELF64_DYNAMIC_BYTES;
    require_count(entries, MAX_ELF_DYNAMIC_ENTRIES, label, "dynamic")?;
    let base = usize::try_from(dynamic.file_offset)
        .map_err(|_| format!("{label} dynamic-table offset does not fit this host"))?;
    let mut info = DynamicInfo::default();
    for index in 0..entries {
        let relative = index
            .checked_mul(ELF64_DYNAMIC_BYTES)
            .ok_or_else(|| format!("{label} dynamic-entry offset overflows u64"))?;
        let offset = base
            .checked_add(
                usize::try_from(relative)
                    .map_err(|_| format!("{label} dynamic-entry offset does not fit this host"))?,
            )
            .ok_or_else(|| format!("{label} dynamic-entry offset overflows usize"))?;
        let tag = read_u64(bytes, offset, label, "dynamic tag")?;
        let value = read_u64(bytes, offset + 8, label, "dynamic value")?;
        match tag {
            DT_NULL => break,
            DT_HASH => info.hash = Some(value),
            DT_GNU_HASH => info.gnu_hash = Some(value),
            DT_STRTAB => info.string_table = Some(value),
            DT_STRSZ => info.string_table_size = value,
            DT_SYMTAB => info.symbol_table = Some(value),
            DT_SYMENT => info.symbol_entry_size = value,
            DT_RELA => info.rela = Some(value),
            DT_RELASZ => info.rela_size = value,
            DT_RELAENT => info.rela_entry_size = value,
            DT_REL => info.rel = Some(value),
            DT_RELSZ => info.rel_size = value,
            DT_RELENT => info.rel_entry_size = value,
            DT_JMPREL => info.jump_relocations = Some(value),
            DT_PLTRELSZ => info.jump_relocations_size = value,
            DT_PLTREL => info.jump_relocation_kind = value,
            _ => {}
        }
    }
    Ok(info)
}

fn preflight_sysv_hash(
    bytes: &[u8],
    program_headers: &[ProgramHeader],
    address: u64,
    label: &str,
) -> Result<u64, String> {
    let offset = mapped_offset(program_headers, address, label, "System V hash table")?;
    let bucket_count = u64::from(read_u32(bytes, offset, label, "hash bucket count")?);
    let symbol_count = u64::from(read_u32(bytes, offset + 4, label, "hash symbol count")?);
    require_count(bucket_count, MAX_ELF_HASH_BUCKETS, label, "hash bucket")?;
    require_count(symbol_count, MAX_ELF_SYMBOLS, label, "dynamic symbol")?;
    let words = 2_u64
        .checked_add(bucket_count)
        .and_then(|value| value.checked_add(symbol_count))
        .ok_or_else(|| format!("{label} System V hash table word count overflows u64"))?;
    let byte_length = words
        .checked_mul(4)
        .ok_or_else(|| format!("{label} System V hash table byte length overflows u64"))?;
    require_table_bytes(
        byte_length,
        MAX_ELF_HASH_TABLE_BYTES,
        label,
        "System V hash table",
    )?;
    checked_file_range(
        u64::try_from(offset)
            .map_err(|_| format!("{label} System V hash offset does not fit ELF64"))?,
        byte_length,
        bytes.len(),
        label,
        "System V hash table",
    )?;
    Ok(symbol_count)
}

fn preflight_gnu_hash(
    bytes: &[u8],
    program_headers: &[ProgramHeader],
    address: u64,
    label: &str,
) -> Result<u64, String> {
    let offset = mapped_offset(program_headers, address, label, "GNU hash table")?;
    let bucket_count = u64::from(read_u32(bytes, offset, label, "GNU hash bucket count")?);
    let minimum_symbol = u64::from(read_u32(
        bytes,
        offset + 4,
        label,
        "GNU hash minimum symbol",
    )?);
    let bloom_count = u64::from(read_u32(bytes, offset + 8, label, "GNU hash bloom count")?);
    require_count(bucket_count, MAX_ELF_HASH_BUCKETS, label, "GNU hash bucket")?;
    require_count(bloom_count, MAX_ELF_HASH_BUCKETS, label, "GNU hash bloom")?;
    require_count(minimum_symbol, MAX_ELF_SYMBOLS, label, "dynamic symbol")?;
    let bloom_bytes = bloom_count
        .checked_mul(8)
        .ok_or_else(|| format!("{label} GNU hash bloom byte length overflows u64"))?;
    let bucket_bytes = bucket_count
        .checked_mul(4)
        .ok_or_else(|| format!("{label} GNU hash bucket byte length overflows u64"))?;
    let bucket_offset = offset
        .checked_add(16)
        .and_then(|value| value.checked_add(usize::try_from(bloom_bytes).ok()?))
        .ok_or_else(|| format!("{label} GNU hash bucket offset overflows usize"))?;
    let bucket_end = bucket_offset
        .checked_add(
            usize::try_from(bucket_bytes)
                .map_err(|_| format!("{label} GNU hash bucket bytes do not fit this host"))?,
        )
        .ok_or_else(|| format!("{label} GNU hash bucket range overflows usize"))?;
    if bucket_end > bytes.len() {
        return Err(format!(
            "{label} GNU hash buckets extend past the object bytes"
        ));
    }
    let mut maximum_bucket = 0_u64;
    for index in 0..bucket_count {
        let relative = usize::try_from(
            index
                .checked_mul(4)
                .ok_or_else(|| format!("{label} GNU hash bucket offset overflows u64"))?,
        )
        .map_err(|_| format!("{label} GNU hash bucket offset does not fit this host"))?;
        maximum_bucket = maximum_bucket.max(u64::from(read_u32(
            bytes,
            bucket_offset + relative,
            label,
            "GNU hash bucket",
        )?));
    }
    if maximum_bucket < minimum_symbol {
        return Ok(0);
    }
    require_count(maximum_bucket, MAX_ELF_SYMBOLS, label, "dynamic symbol")?;
    let skipped_chains = maximum_bucket - minimum_symbol;
    let chain_offset = bucket_end
        .checked_add(
            usize::try_from(
                skipped_chains
                    .checked_mul(4)
                    .ok_or_else(|| format!("{label} GNU hash chain offset overflows u64"))?,
            )
            .map_err(|_| format!("{label} GNU hash chain offset does not fit this host"))?,
        )
        .ok_or_else(|| format!("{label} GNU hash chain offset overflows usize"))?;
    let mut symbol_count = maximum_bucket;
    let mut cursor = chain_offset;
    loop {
        symbol_count = symbol_count
            .checked_add(1)
            .ok_or_else(|| format!("{label} GNU hash symbol count overflows u64"))?;
        require_count(symbol_count, MAX_ELF_SYMBOLS, label, "dynamic symbol")?;
        let hash = read_u32(bytes, cursor, label, "GNU hash chain")?;
        cursor = cursor
            .checked_add(4)
            .ok_or_else(|| format!("{label} GNU hash chain offset overflows usize"))?;
        let table_bytes = cursor
            .checked_sub(offset)
            .ok_or_else(|| format!("{label} GNU hash table range underflows"))?;
        require_table_bytes(
            u64::try_from(table_bytes)
                .map_err(|_| format!("{label} GNU hash table bytes do not fit ELF64"))?,
            MAX_ELF_HASH_TABLE_BYTES,
            label,
            "GNU hash table",
        )?;
        if hash & 1 != 0 {
            return Ok(symbol_count);
        }
    }
}

fn preflight_dynamic_relocations(
    bytes: &[u8],
    program_headers: &[ProgramHeader],
    info: &DynamicInfo,
    label: &str,
) -> Result<u64, String> {
    let mut maximum_symbol = 0_u64;
    for (address, byte_length, entry_size, table) in [
        (
            info.rela,
            info.rela_size,
            ELF64_RELA_BYTES,
            "dynamic RELA table",
        ),
        (
            info.rel,
            info.rel_size,
            ELF64_REL_BYTES,
            "dynamic REL table",
        ),
        (
            info.jump_relocations,
            info.jump_relocations_size,
            if info.jump_relocation_kind == DT_RELA {
                ELF64_RELA_BYTES
            } else {
                ELF64_REL_BYTES
            },
            "PLT relocation table",
        ),
    ] {
        if byte_length == 0 {
            continue;
        }
        if table == "dynamic RELA table" && info.rela_entry_size != ELF64_RELA_BYTES {
            return Err(format!(
                "{label} dynamic RELA entry size {} is not {ELF64_RELA_BYTES} bytes",
                info.rela_entry_size
            ));
        }
        if table == "dynamic REL table" && info.rel_entry_size != ELF64_REL_BYTES {
            return Err(format!(
                "{label} dynamic REL entry size {} is not {ELF64_REL_BYTES} bytes",
                info.rel_entry_size
            ));
        }
        if !byte_length.is_multiple_of(entry_size) {
            return Err(format!(
                "{label} {table} byte length is not divisible by {entry_size}"
            ));
        }
        let count = byte_length / entry_size;
        require_count(count, MAX_ELF_RELOCATIONS, label, "dynamic relocation")?;
        let address =
            address.ok_or_else(|| format!("{label} {table} size has no table address"))?;
        let offset = mapped_offset(program_headers, address, label, table)?;
        checked_file_range(
            u64::try_from(offset)
                .map_err(|_| format!("{label} {table} offset does not fit ELF64"))?,
            byte_length,
            bytes.len(),
            label,
            table,
        )?;
        for index in 0..count {
            let relative = index
                .checked_mul(entry_size)
                .ok_or_else(|| format!("{label} {table} entry offset overflows u64"))?;
            let entry_offset = offset
                .checked_add(
                    usize::try_from(relative)
                        .map_err(|_| format!("{label} {table} offset does not fit this host"))?,
                )
                .ok_or_else(|| format!("{label} {table} offset overflows usize"))?;
            let relocation_info = read_u64(bytes, entry_offset + 8, label, table)?;
            maximum_symbol = maximum_symbol.max(relocation_info >> 32);
        }
    }
    if maximum_symbol == 0 {
        Ok(0)
    } else {
        maximum_symbol
            .checked_add(1)
            .ok_or_else(|| format!("{label} relocation symbol count overflows u64"))
    }
}

fn mapped_offset(
    program_headers: &[ProgramHeader],
    address: u64,
    label: &str,
    table: &str,
) -> Result<usize, String> {
    let offset = virtual_to_file_offset(program_headers, address)
        .ok_or_else(|| format!("{label} {table} is not mapped by a load segment"))?;
    usize::try_from(offset).map_err(|_| format!("{label} {table} offset does not fit this host"))
}

fn virtual_to_file_offset(program_headers: &[ProgramHeader], address: u64) -> Option<u64> {
    for header in program_headers {
        if header.kind == PT_LOAD && address >= header.virtual_address {
            let relative = address - header.virtual_address;
            if relative < header.memory_size {
                return header.file_offset.checked_add(relative);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn mapped_control(byte_length: usize) -> (Vec<u8>, ProgramHeader) {
        (
            vec![0_u8; byte_length],
            ProgramHeader {
                kind: PT_LOAD,
                file_offset: 0,
                virtual_address: 0,
                file_size: byte_length as u64,
                memory_size: byte_length as u64,
            },
        )
    }

    #[test]
    fn system_v_hash_symbol_count_is_rejected_before_goblin() {
        let (mut bytes, load) = mapped_control(64);
        write_u32(&mut bytes, 32, 1);
        write_u32(&mut bytes, 36, u32::try_from(MAX_ELF_SYMBOLS + 1).unwrap());
        assert!(
            preflight_sysv_hash(&bytes, &[load], 32, "control")
                .unwrap_err()
                .contains("dynamic symbol count 1048577")
        );
    }

    #[test]
    fn gnu_hash_bucket_count_is_rejected_before_goblin() {
        let (mut bytes, load) = mapped_control(64);
        write_u32(
            &mut bytes,
            32,
            u32::try_from(MAX_ELF_HASH_BUCKETS + 1).unwrap(),
        );
        write_u32(&mut bytes, 36, 1);
        write_u32(&mut bytes, 40, 1);
        assert!(
            preflight_gnu_hash(&bytes, &[load], 32, "control")
                .unwrap_err()
                .contains("GNU hash bucket count 1048577")
        );
    }
}
