const CORE_MODULE_HEADER: &[u8; 8] = b"\0asm\x01\0\0\0";

// These are harness amplification ceilings, not WebAssembly format maxima.
// A 256 MiB module and 64 MiB section/code aggregate leave wide headroom for
// optimized Rust-WASM. The 65,536-entry general vectors, 256-value signatures,
// 16,384 element/data segments, 262,144 aggregate signature values and element
// items, and one million aggregate locals are all far above the reviewed
// fixture while preventing wasmparser's much larger nested allocations and
// scans. A single function is limited to 1 MiB and 32,768 locals so validator
// stack work and local tracking stay bounded independently of the whole file.
pub(super) const REVIEWED_CORE_WASM_LIMITS: CoreWasmLimits = CoreWasmLimits {
    max_file_bytes: 256 * 1024 * 1024,
    max_sections: 4_096,
    max_section_bytes: 64 * 1024 * 1024,
    max_types: 65_536,
    max_imports: 65_536,
    max_functions: 65_536,
    max_tables: 64,
    max_memories: 8,
    max_globals: 65_536,
    max_exports: 65_536,
    max_element_segments: 16_384,
    max_data_segments: 16_384,
    max_signature_params: 256,
    max_signature_results: 256,
    max_aggregate_params: 262_144,
    max_aggregate_results: 262_144,
    max_element_items: 65_536,
    max_aggregate_element_items: 262_144,
    max_code_bodies: 65_536,
    max_code_body_bytes: 1024 * 1024,
    max_aggregate_code_bytes: 64 * 1024 * 1024,
    max_local_groups: 4_096,
    max_aggregate_local_groups: 65_536,
    max_locals_per_body: 32_768,
    max_aggregate_locals: 1_048_576,
};

#[derive(Clone, Copy)]
pub(super) struct CoreWasmLimits {
    pub(super) max_file_bytes: usize,
    pub(super) max_sections: usize,
    pub(super) max_section_bytes: usize,
    pub(super) max_types: usize,
    pub(super) max_imports: usize,
    pub(super) max_functions: usize,
    pub(super) max_tables: usize,
    pub(super) max_memories: usize,
    pub(super) max_globals: usize,
    pub(super) max_exports: usize,
    pub(super) max_element_segments: usize,
    pub(super) max_data_segments: usize,
    pub(super) max_signature_params: usize,
    pub(super) max_signature_results: usize,
    pub(super) max_aggregate_params: usize,
    pub(super) max_aggregate_results: usize,
    pub(super) max_element_items: usize,
    pub(super) max_aggregate_element_items: usize,
    pub(super) max_code_bodies: usize,
    pub(super) max_code_body_bytes: usize,
    pub(super) max_aggregate_code_bytes: usize,
    pub(super) max_local_groups: usize,
    pub(super) max_aggregate_local_groups: usize,
    pub(super) max_locals_per_body: usize,
    pub(super) max_aggregate_locals: usize,
}

#[derive(Default)]
struct AggregateCounts {
    types: usize,
    imports: usize,
    functions: usize,
    tables: usize,
    memories: usize,
    globals: usize,
    exports: usize,
    element_segments: usize,
    data_segments: usize,
    params: usize,
    results: usize,
    element_items: usize,
    code_bodies: usize,
    code_bytes: usize,
    local_groups: usize,
    locals: usize,
}

pub(super) fn preflight_core_module(bytes: &[u8], limits: CoreWasmLimits) -> Result<(), String> {
    require_at_most(bytes.len(), limits.max_file_bytes, "module bytes")?;
    if bytes.get(..CORE_MODULE_HEADER.len()) != Some(CORE_MODULE_HEADER) {
        return Err(
            "bounded WebAssembly input is not an executable core version-1 module".to_owned(),
        );
    }

    let mut module = ByteReader::new(bytes, 0);
    module.skip(CORE_MODULE_HEADER.len(), "core module header")?;
    let mut section_count = 0_usize;
    let mut aggregate = AggregateCounts::default();
    while !module.is_empty() {
        section_count = checked_add(section_count, 1, "section count")?;
        require_at_most(section_count, limits.max_sections, "section count")?;
        let section_id = module.read_u8("section id")?;
        let section_size = module.read_var_u32("section byte length")? as usize;
        require_at_most(
            section_size,
            limits.max_section_bytes,
            "section byte length",
        )?;
        let mut section = module.take(section_size, "section payload")?;
        match section_id {
            0 => {}
            1 => preflight_types(&mut section, limits, &mut aggregate)?,
            2 => preflight_simple_vector(
                &mut section,
                limits.max_imports,
                &mut aggregate.imports,
                "imports",
            )?,
            3 => preflight_simple_vector(
                &mut section,
                limits.max_functions,
                &mut aggregate.functions,
                "functions",
            )?,
            4 => preflight_simple_vector(
                &mut section,
                limits.max_tables,
                &mut aggregate.tables,
                "tables",
            )?,
            5 => preflight_simple_vector(
                &mut section,
                limits.max_memories,
                &mut aggregate.memories,
                "memories",
            )?,
            6 => preflight_simple_vector(
                &mut section,
                limits.max_globals,
                &mut aggregate.globals,
                "globals",
            )?,
            7 => preflight_simple_vector(
                &mut section,
                limits.max_exports,
                &mut aggregate.exports,
                "exports",
            )?,
            8 => {}
            9 => preflight_elements(&mut section, limits, &mut aggregate)?,
            10 => preflight_code(&mut section, limits, &mut aggregate)?,
            11 => preflight_simple_vector(
                &mut section,
                limits.max_data_segments,
                &mut aggregate.data_segments,
                "data segments",
            )?,
            12 => {
                let count = section.read_var_u32("declared data segment count")? as usize;
                require_at_most(
                    count,
                    limits.max_data_segments,
                    "declared data segment count",
                )?;
            }
            13 => {
                return Err(
                    "bounded core WebAssembly accepts WASM2 only; tag sections are unsupported"
                        .to_owned(),
                );
            }
            _ => {
                return Err(format!(
                    "bounded core WebAssembly has unknown section id {section_id}"
                ));
            }
        }
    }
    Ok(())
}

fn preflight_simple_vector(
    section: &mut ByteReader<'_>,
    limit: usize,
    aggregate: &mut usize,
    label: &str,
) -> Result<(), String> {
    let count = section.read_var_u32(label)? as usize;
    require_at_most(count, limit, label)?;
    *aggregate = checked_add(*aggregate, count, label)?;
    require_at_most(*aggregate, limit, &format!("aggregate {label}"))
}

fn preflight_types(
    section: &mut ByteReader<'_>,
    limits: CoreWasmLimits,
    aggregate: &mut AggregateCounts,
) -> Result<(), String> {
    let count = section.read_var_u32("types")? as usize;
    require_at_most(count, limits.max_types, "types")?;
    aggregate.types = checked_add(aggregate.types, count, "aggregate types")?;
    require_at_most(aggregate.types, limits.max_types, "aggregate types")?;
    for _ in 0..count {
        let form = section.read_u8("core type form")?;
        if form != 0x60 {
            let description = match form {
                0x4e => "explicit recursive groups",
                0x4f | 0x50 => "subtyping",
                0x5e => "GC array types",
                0x5f => "GC struct types",
                _ => "non-function type forms",
            };
            return Err(format!(
                "bounded WASM2 core module rejects {description} before wasmparser"
            ));
        }
        let params = section.read_var_u32("function parameter count")? as usize;
        require_at_most(
            params,
            limits.max_signature_params,
            "function parameter count",
        )?;
        aggregate.params = checked_add(aggregate.params, params, "aggregate parameters")?;
        require_at_most(
            aggregate.params,
            limits.max_aggregate_params,
            "aggregate parameters",
        )?;
        for _ in 0..params {
            read_wasm2_value_type(section, "function parameter type")?;
        }

        let results = section.read_var_u32("function result count")? as usize;
        require_at_most(
            results,
            limits.max_signature_results,
            "function result count",
        )?;
        aggregate.results = checked_add(aggregate.results, results, "aggregate results")?;
        require_at_most(
            aggregate.results,
            limits.max_aggregate_results,
            "aggregate results",
        )?;
        for _ in 0..results {
            read_wasm2_value_type(section, "function result type")?;
        }
    }
    section.require_empty("type section")
}

fn preflight_elements(
    section: &mut ByteReader<'_>,
    limits: CoreWasmLimits,
    aggregate: &mut AggregateCounts,
) -> Result<(), String> {
    let count = section.read_var_u32("element segments")? as usize;
    require_at_most(count, limits.max_element_segments, "element segments")?;
    aggregate.element_segments = checked_add(
        aggregate.element_segments,
        count,
        "aggregate element segments",
    )?;
    require_at_most(
        aggregate.element_segments,
        limits.max_element_segments,
        "aggregate element segments",
    )?;
    for _ in 0..count {
        let flags = section.read_var_u32("element segment flags")?;
        if flags > 7 {
            return Err(format!(
                "bounded WASM2 element segment has unsupported flags {flags}"
            ));
        }
        if flags & 1 == 0 {
            if flags & 2 != 0 {
                let _ = section.read_var_u32("element table index")?;
            }
            skip_const_expression(section)?;
        }
        let expressions = flags & 4 != 0;
        if flags & 3 != 0 {
            if expressions {
                read_wasm2_reference_type(section, "element reference type")?;
            } else if section.read_u8("element external kind")? != 0 {
                return Err("bounded WASM2 element segment is not function-valued".to_owned());
            }
        }
        let item_count = section.read_var_u32("element item count")? as usize;
        require_at_most(item_count, limits.max_element_items, "element item count")?;
        aggregate.element_items = checked_add(
            aggregate.element_items,
            item_count,
            "aggregate element items",
        )?;
        require_at_most(
            aggregate.element_items,
            limits.max_aggregate_element_items,
            "aggregate element items",
        )?;
        for _ in 0..item_count {
            if expressions {
                skip_const_expression(section)?;
            } else {
                let _ = section.read_var_u32("element function index")?;
            }
        }
    }
    section.require_empty("element section")
}

fn preflight_code(
    section: &mut ByteReader<'_>,
    limits: CoreWasmLimits,
    aggregate: &mut AggregateCounts,
) -> Result<(), String> {
    let count = section.read_var_u32("code bodies")? as usize;
    require_at_most(count, limits.max_code_bodies, "code bodies")?;
    aggregate.code_bodies = checked_add(aggregate.code_bodies, count, "aggregate code bodies")?;
    require_at_most(
        aggregate.code_bodies,
        limits.max_code_bodies,
        "aggregate code bodies",
    )?;
    for _ in 0..count {
        let body_size = section.read_var_u32("function body byte length")? as usize;
        require_at_most(
            body_size,
            limits.max_code_body_bytes,
            "function body byte length",
        )?;
        aggregate.code_bytes = checked_add(
            aggregate.code_bytes,
            body_size,
            "aggregate function body bytes",
        )?;
        require_at_most(
            aggregate.code_bytes,
            limits.max_aggregate_code_bytes,
            "aggregate function body bytes",
        )?;
        let mut body = section.take(body_size, "function body")?;
        preflight_locals(&mut body, limits, aggregate)?;
    }
    section.require_empty("code section")
}

fn preflight_locals(
    body: &mut ByteReader<'_>,
    limits: CoreWasmLimits,
    aggregate: &mut AggregateCounts,
) -> Result<(), String> {
    let group_count = body.read_var_u32("local declaration groups")? as usize;
    require_at_most(
        group_count,
        limits.max_local_groups,
        "local declaration groups",
    )?;
    aggregate.local_groups = checked_add(
        aggregate.local_groups,
        group_count,
        "aggregate local declaration groups",
    )?;
    require_at_most(
        aggregate.local_groups,
        limits.max_aggregate_local_groups,
        "aggregate local declaration groups",
    )?;

    let mut body_locals = 0_usize;
    for _ in 0..group_count {
        let count = body.read_var_u32("local count")? as usize;
        body_locals = checked_add(body_locals, count, "function locals")?;
        require_at_most(body_locals, limits.max_locals_per_body, "function locals")?;
        aggregate.locals = checked_add(aggregate.locals, count, "aggregate locals")?;
        require_at_most(
            aggregate.locals,
            limits.max_aggregate_locals,
            "aggregate locals",
        )?;
        read_wasm2_value_type(body, "local value type")?;
    }
    Ok(())
}

fn skip_const_expression(reader: &mut ByteReader<'_>) -> Result<(), String> {
    match reader.read_u8("constant-expression opcode")? {
        0x23 | 0xd2 => {
            let _ = reader.read_var_u32("constant-expression index")?;
        }
        0x41 => reader.skip_leb(5, "i32 constant")?,
        0x42 => reader.skip_leb(10, "i64 constant")?,
        0x43 => reader.skip(4, "f32 constant")?,
        0x44 => reader.skip(8, "f64 constant")?,
        0xd0 => reader.skip_leb(5, "reference heap type")?,
        0xfd => {
            let opcode = reader.read_var_u32("SIMD constant opcode")?;
            if opcode != 12 {
                return Err(format!(
                    "bounded WASM2 constant expression has unsupported SIMD opcode {opcode}"
                ));
            }
            reader.skip(16, "v128 constant")?;
        }
        opcode => {
            return Err(format!(
                "bounded WASM2 constant expression has unsupported opcode 0x{opcode:02x}"
            ));
        }
    }
    if reader.read_u8("constant-expression end")? != 0x0b {
        return Err("bounded WASM2 constant expression has no immediate end opcode".to_owned());
    }
    Ok(())
}

fn read_wasm2_value_type(reader: &mut ByteReader<'_>, label: &str) -> Result<(), String> {
    match reader.read_u8(label)? {
        0x7f | 0x7e | 0x7d | 0x7c | 0x7b | 0x70 | 0x6f => Ok(()),
        value => Err(format!(
            "bounded WASM2 core module has unsupported {label} 0x{value:02x}"
        )),
    }
}

fn read_wasm2_reference_type(reader: &mut ByteReader<'_>, label: &str) -> Result<(), String> {
    match reader.read_u8(label)? {
        0x70 | 0x6f => Ok(()),
        value => Err(format!(
            "bounded WASM2 core module has unsupported {label} 0x{value:02x}"
        )),
    }
}

fn checked_add(left: usize, right: usize, label: &str) -> Result<usize, String> {
    left.checked_add(right)
        .ok_or_else(|| format!("bounded WebAssembly {label} overflows usize"))
}

fn require_at_most(observed: usize, maximum: usize, label: &str) -> Result<(), String> {
    if observed > maximum {
        return Err(format!(
            "bounded WebAssembly {label} {observed} exceeds the reviewed limit {maximum}"
        ));
    }
    Ok(())
}

struct ByteReader<'a> {
    bytes: &'a [u8],
    position: usize,
    origin: usize,
}

impl<'a> ByteReader<'a> {
    fn new(bytes: &'a [u8], origin: usize) -> Self {
        Self {
            bytes,
            position: 0,
            origin,
        }
    }

    fn is_empty(&self) -> bool {
        self.position == self.bytes.len()
    }

    fn read_u8(&mut self, label: &str) -> Result<u8, String> {
        let value = *self.bytes.get(self.position).ok_or_else(|| {
            format!(
                "bounded WebAssembly has truncated {label} at byte {}",
                self.origin + self.position
            )
        })?;
        self.position = checked_add(self.position, 1, label)?;
        Ok(value)
    }

    fn read_var_u32(&mut self, label: &str) -> Result<u32, String> {
        let mut value = 0_u32;
        for byte_index in 0..5 {
            let byte = self.read_u8(label)?;
            if byte_index == 4 && byte & 0xf0 != 0 {
                return Err(format!("bounded WebAssembly {label} exceeds u32"));
            }
            value |= u32::from(byte & 0x7f) << (byte_index * 7);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(format!("bounded WebAssembly has unterminated {label}"))
    }

    fn skip_leb(&mut self, maximum_bytes: usize, label: &str) -> Result<(), String> {
        for _ in 0..maximum_bytes {
            if self.read_u8(label)? & 0x80 == 0 {
                return Ok(());
            }
        }
        Err(format!("bounded WebAssembly has overlong {label}"))
    }

    fn skip(&mut self, count: usize, label: &str) -> Result<(), String> {
        let end = checked_add(self.position, count, label)?;
        if end > self.bytes.len() {
            return Err(format!(
                "bounded WebAssembly has truncated {label} at byte {}",
                self.origin + self.position
            ));
        }
        self.position = end;
        Ok(())
    }

    fn take(&mut self, count: usize, label: &str) -> Result<ByteReader<'a>, String> {
        let start = self.position;
        self.skip(count, label)?;
        Ok(ByteReader::new(
            &self.bytes[start..self.position],
            self.origin + start,
        ))
    }

    fn require_empty(&self, label: &str) -> Result<(), String> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "bounded WebAssembly {label} has {} unconsumed bytes",
                self.bytes.len() - self.position
            ))
        }
    }
}
