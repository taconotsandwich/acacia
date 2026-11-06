use goblin::elf::{
    Elf, ProgramHeader,
    dynamic::DF_1_PIE,
    header::{ELFCLASS64, ELFDATA2LSB, EM_AARCH64, ET_DYN},
    program_header::{PF_X, PT_DYNAMIC, PT_INTERP, PT_LOAD},
    section_header::SHN_UNDEF,
    sym::{STB_GLOBAL, STB_WEAK, STT_FUNC, STV_DEFAULT, STV_PROTECTED},
};

use super::elf_preflight::preflight_aarch64_elf;

pub(super) fn require_aarch64_runtime_shared_object(
    bytes: &[u8],
    label: &str,
    required_export: &str,
) -> Result<(), String> {
    preflight_aarch64_elf(bytes, label)?;
    let elf = Elf::parse(bytes)
        .map_err(|error| format!("{label} is not a parseable ELF object: {error}"))?;
    if elf.header.e_ident[4] != ELFCLASS64
        || elf.header.e_ident[5] != ELFDATA2LSB
        || elf.header.e_type != ET_DYN
        || elf.header.e_machine != EM_AARCH64
    {
        return Err(format!(
            "{label} is not a little-endian ELF64 AArch64 dynamic object"
        ));
    }
    if elf
        .program_headers
        .iter()
        .any(|header| header.p_type == PT_INTERP)
        || elf
            .dynamic
            .as_ref()
            .is_some_and(|dynamic| dynamic.info.flags_1 & DF_1_PIE != 0)
    {
        return Err(format!(
            "{label} is a PIE/interpreter-bearing object, not an Android shared library"
        ));
    }
    let byte_length = u64::try_from(bytes.len())
        .map_err(|_| format!("{label} byte length cannot be represented as an ELF64 file size"))?;
    for header in elf
        .program_headers
        .iter()
        .filter(|header| header.p_type == PT_LOAD)
    {
        if header.p_filesz > header.p_memsz {
            return Err(format!(
                "{label} has a load segment whose file size exceeds its memory size"
            ));
        }
        if header
            .p_offset
            .checked_add(header.p_filesz)
            .is_none_or(|end| end > byte_length)
        {
            return Err(format!(
                "{label} has a load segment whose file range extends past the object bytes"
            ));
        }
    }
    let load_segments = elf
        .program_headers
        .iter()
        .filter(|header| header.p_type == PT_LOAD && header.p_filesz > 0)
        .collect::<Vec<_>>();
    if !load_segments
        .iter()
        .any(|header| header.p_flags & PF_X != 0)
    {
        return Err(format!("{label} has no executable load segment"));
    }
    let dynamic_segments = elf
        .program_headers
        .iter()
        .filter(|header| header.p_type == PT_DYNAMIC && header.p_filesz > 0)
        .collect::<Vec<_>>();
    if dynamic_segments.len() != 1
        || !load_segments.iter().any(|load| {
            segment_contains_file(load, dynamic_segments[0])
                && segment_contains_memory(load, dynamic_segments[0])
        })
    {
        return Err(format!(
            "{label} does not have one dynamic table mapped by a load segment"
        ));
    }
    let exported_entry = elf.dynsyms.iter().any(|symbol| {
        symbol.st_type() == STT_FUNC
            && matches!(symbol.st_bind(), STB_GLOBAL | STB_WEAK)
            && matches!(symbol.st_visibility(), STV_DEFAULT | STV_PROTECTED)
            && symbol.st_shndx != SHN_UNDEF as usize
            && elf.dynstrtab.get_at(symbol.st_name) == Some(required_export)
            && load_segments.iter().any(|load| {
                load.p_flags & PF_X != 0
                    && range_contains(
                        load.p_vaddr,
                        load.p_memsz,
                        symbol.st_value,
                        symbol.st_size.max(1),
                    )
            })
    });
    if !exported_entry {
        return Err(format!(
            "{label} has no mapped exported function `{required_export}`"
        ));
    }
    Ok(())
}

fn segment_contains_file(owner: &ProgramHeader, nested: &ProgramHeader) -> bool {
    range_contains(
        owner.p_offset,
        owner.p_filesz,
        nested.p_offset,
        nested.p_filesz,
    )
}

fn segment_contains_memory(owner: &ProgramHeader, nested: &ProgramHeader) -> bool {
    range_contains(owner.p_vaddr, owner.p_memsz, nested.p_vaddr, nested.p_memsz)
}

fn range_contains(owner_start: u64, owner_len: u64, nested_start: u64, nested_len: u64) -> bool {
    owner_start
        .checked_add(owner_len)
        .zip(nested_start.checked_add(nested_len))
        .is_some_and(|(owner_end, nested_end)| {
            nested_start >= owner_start && nested_end <= owner_end
        })
}
