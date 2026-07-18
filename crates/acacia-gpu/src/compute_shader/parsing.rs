/// Parse `@compute @workgroup_size(X, Y, Z) fn name(...)` from WGSL source.
/// This is a simple regex-free parser. It looks for lines with `@compute` and
/// extracts the workgroup size and function name.
fn parse_kernels(source: &str) -> Vec<ComputeKernel> {
    let mut kernels = Vec::new();
    let mut chars = source.char_indices().peekable();

    while let Some((i, _)) = chars.peek() {
        let remaining = &source[*i..];

        if remaining.starts_with("@compute") {
            // Find @workgroup_size(x, y, z)
            let wg_size = if let Some(wg_start) = remaining.find("@workgroup_size(") {
                let args_start = wg_start + "@workgroup_size(".len();
                if let Some(paren_end) = remaining[args_start..].find(')') {
                    let args = &remaining[args_start..args_start + paren_end];
                    parse_workgroup_size(args)
                } else {
                    [1, 1, 1]
                }
            } else {
                [1, 1, 1]
            };

            // Find "fn name("
            if let Some(fn_pos) = remaining.find("fn ") {
                let name_start = fn_pos + 3;
                let name_end = remaining[name_start..]
                    .find('(')
                    .map(|p| name_start + p)
                    .unwrap_or(name_start);
                let name = remaining[name_start..name_end].trim().to_string();
                if !name.is_empty() {
                    kernels.push(ComputeKernel {
                        name,
                        workgroup_size: wg_size,
                        bind_group_layout: None,
                        pipeline: None,
                    });
                }
            }

            // Skip past this @compute block
            let skip = remaining.find("fn ").unwrap_or(8) + 3;
            for _ in 0..skip {
                chars.next();
            }
        } else {
            chars.next();
        }
    }

    kernels
}

fn parse_storage_buffer_layouts(source: &str) -> Vec<ComputeStorageBufferLayout> {
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("var<storage") {
                return None;
            }
            let group = extract_attribute_u32(statement, "@group(")?;
            if group != 0 {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(")?;
            let name = extract_var_name(statement)?;
            let read_only = storage_binding_is_read_only(statement);
            Some(ComputeStorageBufferLayout {
                name,
                binding,
                read_only,
            })
        })
        .collect()
}

fn parse_uniform_layouts(source: &str) -> Vec<ComputeUniformLayout> {
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("var<uniform>") {
                return None;
            }
            let group = extract_attribute_u32(statement, "@group(")?;
            if group != 0 {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(")?;
            let name = extract_var_name(statement)?;
            Some(ComputeUniformLayout { name, binding })
        })
        .collect()
}

fn parse_texture_layouts(source: &str) -> Vec<ComputeTextureLayout> {
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("texture_2d<") || statement.contains("texture_storage_") {
                return None;
            }
            let group = extract_attribute_u32(statement, "@group(")?;
            if group != 0 {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(")?;
            let name = extract_plain_var_name(statement)?;
            let sample_type = parse_texture_sample_type(statement)?;
            Some(ComputeTextureLayout {
                name,
                binding,
                sample_type,
            })
        })
        .collect()
}

fn parse_texture_sample_type(statement: &str) -> Option<ComputeTextureSampleType> {
    if statement.contains("texture_2d<f32>") {
        Some(ComputeTextureSampleType::Float)
    } else {
        None
    }
}

fn parse_unsupported_bindings(source: &str) -> Vec<ComputeUnsupportedBinding> {
    let storage = parse_storage_buffer_layouts(source);
    let uniforms = parse_uniform_layouts(source);
    let textures = parse_texture_layouts(source);
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("@binding(") || !statement.contains("var") {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(");
            let name = extract_var_name(statement).or_else(|| extract_plain_var_name(statement))?;
            if storage.iter().any(|layout| layout.name == name)
                || uniforms.iter().any(|layout| layout.name == name)
                || textures.iter().any(|layout| layout.name == name)
            {
                return None;
            }
            let reason = if let Some(group) = extract_attribute_u32(statement, "@group(") {
                if group != 0 {
                    format!("only @group(0) compute bindings are supported, found @group({group})")
                } else if statement.contains("texture_2d<u32>")
                    || statement.contains("texture_2d<i32>")
                {
                    "integer sampled runtime texture formats are not implemented".to_string()
                } else if statement.contains("texture_") || statement.contains("sampler") {
                    "texture and sampler compute bindings are not implemented".to_string()
                } else {
                    "binding declaration is not supported by the compute dispatch executor"
                        .to_string()
                }
            } else {
                "compute bindings must declare @group(0)".to_string()
            };
            Some(ComputeUnsupportedBinding {
                name,
                binding,
                reason,
            })
        })
        .collect()
}

fn strip_line_comments(statement: &str) -> String {
    statement
        .lines()
        .map(|line| line.split_once("//").map_or(line, |(before, _)| before))
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_attribute_u32(statement: &str, attribute: &str) -> Option<u32> {
    let start = statement.find(attribute)? + attribute.len();
    let end = statement[start..].find(')')? + start;
    statement[start..end].trim().parse().ok()
}

fn extract_var_name(statement: &str) -> Option<String> {
    let var_pos = statement.find("var<")?;
    let after_var = &statement[var_pos..];
    let close = after_var.find('>')?;
    let after_close = after_var[close + 1..].trim_start();
    let colon = after_close.find(':')?;
    let name = after_close[..colon].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn extract_plain_var_name(statement: &str) -> Option<String> {
    let var_pos = statement.find("var ")?;
    let after_var = statement[var_pos + 4..].trim_start();
    let colon = after_var.find(':')?;
    let name = after_var[..colon].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn storage_binding_is_read_only(statement: &str) -> bool {
    let Some(var_pos) = statement.find("var<storage") else {
        return true;
    };
    let after_var = &statement[var_pos..];
    let Some(close) = after_var.find('>') else {
        return true;
    };
    !after_var[..close].contains("read_write")
}

fn binding_used_by_kernel(
    source: &str,
    kernel_name: &str,
    binding_name: &str,
    kernel_count: usize,
) -> bool {
    if kernel_count <= 1 {
        return true;
    }
    let mut visited = HashSet::new();
    function_uses_identifier(source, kernel_name, binding_name, &mut visited).unwrap_or(true)
}

fn function_uses_identifier(
    source: &str,
    function_name: &str,
    ident: &str,
    visited: &mut HashSet<String>,
) -> Option<bool> {
    if !visited.insert(function_name.to_string()) {
        return Some(false);
    }
    let body = extract_function_body(source, function_name)?;
    if contains_identifier(body, ident) {
        return Some(true);
    }
    for callee in parse_function_names(source) {
        if callee == function_name || !contains_identifier(body, &callee) {
            continue;
        }
        if function_uses_identifier(source, &callee, ident, visited).unwrap_or(true) {
            return Some(true);
        }
    }
    Some(false)
}

fn parse_function_names(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut search_start = 0;
    while let Some(fn_rel) = source[search_start..].find("fn ") {
        let fn_pos = search_start + fn_rel;
        let name_start = fn_pos + 3;
        let Some(name_end_rel) = source[name_start..].find('(') else {
            break;
        };
        let name_end = name_start + name_end_rel;
        let name = source[name_start..name_end].trim();
        if !name.is_empty() {
            names.push(name.to_string());
        }
        search_start = name_end;
    }
    names
}

fn extract_function_body<'a>(source: &'a str, function_name: &str) -> Option<&'a str> {
    let mut search_start = 0;
    while let Some(fn_rel) = source[search_start..].find("fn ") {
        let fn_pos = search_start + fn_rel;
        let name_start = fn_pos + 3;
        let name_end = source[name_start..].find('(')? + name_start;
        if source[name_start..name_end].trim() != function_name {
            search_start = name_end;
            continue;
        }
        let body_start = source[name_end..].find('{')? + name_end;
        let mut depth = 0usize;
        for (offset, ch) in source[body_start..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        let start = body_start + 1;
                        let end = body_start + offset;
                        return Some(&source[start..end]);
                    }
                }
                _ => {}
            }
        }
        return None;
    }
    None
}

fn contains_identifier(source: &str, ident: &str) -> bool {
    source
        .split(|ch: char| !(ch == '_' || ch.is_ascii_alphanumeric()))
        .any(|part| part == ident)
}

fn parse_workgroup_size(args: &str) -> [u32; 3] {
    let parts: Vec<u32> = args
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    [
        parts.first().copied().unwrap_or(1),
        parts.get(1).copied().unwrap_or(1),
        parts.get(2).copied().unwrap_or(1),
    ]
}

/// Parse uniform struct fields from WGSL source. This is a simplified parser
/// that looks for `var<uniform>` blocks and extracts field names with offset
/// estimates based on type sizes.
fn parse_uniforms(source: &str) -> HashMap<String, (usize, usize)> {
    let mut uniforms = HashMap::new();

    // Find struct used with var<uniform>
    // Look for: struct StructName { field: type, ... }
    // Then: var<uniform> name: StructName
    // For simplicity, we parse all struct definitions and map fields.

    let mut offset = 0usize;
    for line in source.lines() {
        let trimmed = line.trim();

        // Look for field definitions like "name: type,"
        if trimmed.contains(':') && !trimmed.starts_with("//") && !trimmed.starts_with('@') {
            // Could be a struct field
            if let Some(colon_pos) = trimmed.find(':') {
                let field_name = trimmed[..colon_pos].trim();
                let type_part = trimmed[colon_pos + 1..].trim().trim_end_matches(',');

                // Skip if it looks like a variable declaration (has var, let, etc.)
                if field_name.starts_with("var")
                    || field_name.starts_with("let")
                    || field_name.starts_with("fn")
                    || field_name.contains(' ')
                    || field_name.contains('<')
                    || field_name.contains('@')
                    || field_name.starts_with('{')
                    || field_name.starts_with('}')
                {
                    continue;
                }

                let size = type_size(type_part);
                if size > 0 && !field_name.starts_with('_') {
                    uniforms.insert(field_name.to_string(), (offset, size));
                    offset += size;
                    // Align to 4 bytes
                    offset = (offset + 3) & !3;
                }
            }
        }
    }

    uniforms
}

/// Estimate the byte size of a WGSL type.
fn type_size(ty: &str) -> usize {
    let ty = ty.trim();
    match ty {
        "f32" | "i32" | "u32" => 4,
        "vec2f" | "vec2<f32>" | "vec2i" | "vec2<i32>" | "vec2u" | "vec2<u32>" => 8,
        "vec3f" | "vec3<f32>" | "vec3i" | "vec3<i32>" | "vec3u" | "vec3<u32>" => 12,
        "vec4f" | "vec4<f32>" | "vec4i" | "vec4<i32>" | "vec4u" | "vec4<u32>" => 16,
        "mat4x4f" | "mat4x4<f32>" => 64,
        "mat3x3f" | "mat3x3<f32>" => 48,
        _ => 0,
    }
}
