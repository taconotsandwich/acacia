pub fn editor_managed_engine_fixture() -> Vec<u8> {
    managed_pe_fixture("Acacia.Engine", Some(("Acacia.Engine", "ReloadBridge")))
}

pub fn managed_pe_fixture(assembly_name: &str, type_name: Option<(&str, &str)>) -> Vec<u8> {
    managed_pe_fixture_with_layout(assembly_name, type_name, false)
}

/// A managed PE fixture; with `populate_extra_tables`, its metadata also
/// holds a Field, a FieldMarshal and a MethodImpl row, 32768 MemberRef rows
/// and four-byte blob heap indexes.
pub fn managed_pe_fixture_with_layout(
    assembly_name: &str,
    type_name: Option<(&str, &str)>,
    populate_extra_tables: bool,
) -> Vec<u8> {
    let (strings, module_index, namespace_index, type_index, assembly_index) = strings_heap(assembly_name, type_name);
    let tables = tables_stream(
        module_index,
        namespace_index,
        type_index,
        assembly_index,
        type_name.is_some(),
        populate_extra_tables,
    );
    let metadata = metadata_root(&tables, &strings);

    let section_size = (0x80 + metadata.len()).max(0x400);
    let mut bytes = vec![0u8; 0x200 + section_size];
    bytes[..2].copy_from_slice(b"MZ");
    put_u32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put_u16(&mut bytes, 0x84, 0x14c);
    put_u16(&mut bytes, 0x86, 1);
    put_u16(&mut bytes, 0x94, 0xe0);

    let optional = 0x98;
    put_u16(&mut bytes, optional, 0x10b);
    put_u32(&mut bytes, optional + 92, 16);
    put_u32(&mut bytes, optional + 96 + 14 * 8, 0x2000);
    put_u32(&mut bytes, optional + 96 + 14 * 8 + 4, 72);

    let section = optional + 0xe0;
    put_u32(&mut bytes, section + 8, section_size);
    put_u32(&mut bytes, section + 12, 0x2000);
    put_u32(&mut bytes, section + 16, section_size);
    put_u32(&mut bytes, section + 20, 0x200);

    let cli = 0x200;
    put_u32(&mut bytes, cli, 72);
    put_u16(&mut bytes, cli + 4, 2);
    put_u16(&mut bytes, cli + 6, 5);
    put_u32(&mut bytes, cli + 8, 0x2080);
    put_u32(&mut bytes, cli + 12, metadata.len());
    put_u32(&mut bytes, cli + 16, 1);
    bytes[0x280..0x280 + metadata.len()].copy_from_slice(&metadata);
    bytes
}

fn strings_heap(assembly_name: &str, type_name: Option<(&str, &str)>) -> (Vec<u8>, u16, u16, u16, u16) {
    let mut heap = vec![0];
    let module = push_string(&mut heap, "fixture.dll");
    let assembly = push_string(&mut heap, assembly_name);
    let (namespace, name) = type_name
        .map(|(namespace, name)| (push_string(&mut heap, namespace), push_string(&mut heap, name)))
        .unwrap_or((0, 0));
    (heap, module, namespace, name, assembly)
}

fn push_string(heap: &mut Vec<u8>, value: &str) -> u16 {
    let index = u16::try_from(heap.len()).expect("fixture strings heap index");
    heap.extend_from_slice(value.as_bytes());
    heap.push(0);
    index
}

fn tables_stream(
    module_index: u16,
    namespace_index: u16,
    type_index: u16,
    assembly_index: u16,
    include_type: bool,
    populate_extra_tables: bool,
) -> Vec<u8> {
    let type_table = if include_type { 1u64 << 2 } else { 0 };
    let extra_mask = if populate_extra_tables {
        (1u64 << 4) | (1u64 << 10) | (1u64 << 13) | (1u64 << 25)
    } else {
        0
    };
    let valid = 1u64 | type_table | extra_mask | (1u64 << 32);
    let type_row_count = usize::from(include_type);
    let extra_row_count_count = if populate_extra_tables { 4 } else { 0 };
    let row_count_count = 2 + type_row_count + extra_row_count_count;
    let blob_size = if populate_extra_tables { 4 } else { 2 };
    let module_size = 10;
    let type_size = type_row_count * 14;
    let extra_size = if populate_extra_tables {
        let field_size = 2 + 2 + blob_size;
        let member_ref_size = 32768 * (2 + 2 + blob_size);
        let field_marshal_size = 2 + blob_size;
        let method_impl_size = 2 + 2 * 4;
        field_size + member_ref_size + field_marshal_size + method_impl_size
    } else {
        0
    };
    let assembly_size = 16 + blob_size + 4;
    let mut bytes = vec![0u8; 24 + row_count_count * 4 + module_size + type_size + extra_size + assembly_size];
    bytes[4] = 2;
    bytes[6] = if populate_extra_tables { 0x04 } else { 0 };
    bytes[7] = 1;
    put_u64(&mut bytes, 8, valid);

    let mut cursor = 24;
    put_u32(&mut bytes, cursor, 1);
    cursor += 4;
    if include_type {
        put_u32(&mut bytes, cursor, 1);
        cursor += 4;
    }
    if populate_extra_tables {
        for count in [1u32, 32768, 1, 1] {
            put_u32(&mut bytes, cursor, count);
            cursor += 4;
        }
    }
    put_u32(&mut bytes, cursor, 1);
    cursor += 4;

    put_u16(&mut bytes, cursor + 2, module_index);
    cursor += module_size;
    if include_type {
        put_u32(&mut bytes, cursor, 1);
        put_u16(&mut bytes, cursor + 4, type_index);
        put_u16(&mut bytes, cursor + 6, namespace_index);
        put_u16(&mut bytes, cursor + 10, 1);
        put_u16(&mut bytes, cursor + 12, 1);
        cursor += type_size;
    }
    cursor += extra_size;
    put_u16(&mut bytes, cursor, 0x8004);
    put_u16(&mut bytes, cursor + 4, 1);
    put_u16(&mut bytes, cursor + 16 + blob_size, assembly_index);
    bytes
}

fn metadata_root(tables: &[u8], strings: &[u8]) -> Vec<u8> {
    let version = b"v4.0.30319\0\0";
    let tables_offset = 64;
    let strings_offset = align_to_four(tables_offset + tables.len());
    let mut bytes = vec![0u8; strings_offset + strings.len()];
    bytes[..4].copy_from_slice(b"BSJB");
    put_u16(&mut bytes, 4, 1);
    put_u16(&mut bytes, 6, 1);
    put_u32(&mut bytes, 12, version.len());
    bytes[16..16 + version.len()].copy_from_slice(version);
    put_u16(&mut bytes, 30, 2);

    put_u32(&mut bytes, 32, tables_offset);
    put_u32(&mut bytes, 36, tables.len());
    bytes[40..43].copy_from_slice(b"#~\0");
    put_u32(&mut bytes, 44, strings_offset);
    put_u32(&mut bytes, 48, strings.len());
    bytes[52..61].copy_from_slice(b"#Strings\0");

    bytes[tables_offset..tables_offset + tables.len()].copy_from_slice(tables);
    bytes[strings_offset..].copy_from_slice(strings);
    bytes
}

fn align_to_four(value: usize) -> usize {
    value.checked_add(3).expect("fixture alignment") & !3
}

fn put_u16(bytes: &mut [u8], offset: usize, value: impl TryInto<u16>) {
    let value = value.try_into().ok().expect("fixture u16");
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut [u8], offset: usize, value: impl TryInto<u32>) {
    let value = value.try_into().ok().expect("fixture u32");
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}
