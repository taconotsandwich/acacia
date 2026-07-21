fn write_scripts_blob(scripts: &toml::Table) -> Result<Vec<u8>, NodeError> {
    let (managed_table, native_entries) = partition_scripts(scripts)?;
    let managed_bytes = if managed_table.is_empty() {
        Vec::new()
    } else {
        binary_value::encode(&toml::Value::Table(managed_table))
    };

    let mut out = Vec::new();
    out.push(SCRIPTS_CONTAINER_V1);
    write_u32_len(&mut out, managed_bytes.len(), "scripts managed payload")?;
    out.extend_from_slice(&managed_bytes);
    write_u32_len(&mut out, native_entries.len(), "native script count")?;
    for (name, tlv) in &native_entries {
        write_u32_len(&mut out, name.len(), "native script name")?;
        out.extend_from_slice(name.as_bytes());
        write_u32_len(&mut out, tlv.len(), "native script field payload")?;
        out.extend_from_slice(tlv);
    }
    Ok(out)
}

/// Decode a v1 scripts container back into a uniform `scripts` table.
fn read_scripts_blob(bytes: &[u8]) -> Result<toml::Table, NodeError> {
    let mut cursor = ReferenceCursor::new(bytes);
    let container_version = cursor.read_u8()?;
    if container_version != SCRIPTS_CONTAINER_V1 {
        return Err(NodeError::BinaryDe(format!(
            "unsupported scripts container version {container_version}; expected v1"
        )));
    }
    let managed_len = cursor.read_u32()? as usize;
    let managed_bytes = cursor.read_bytes(managed_len)?;
    let mut table = if managed_bytes.is_empty() {
        toml::Table::new()
    } else {
        match binary_value::decode(managed_bytes)
            .map_err(|e| NodeError::BinaryDe(format!("scripts managed payload: {e}")))?
        {
            toml::Value::Table(table) => table,
            _ => {
                return Err(NodeError::BinaryDe(
                    "scripts managed payload is not a table".to_string(),
                ));
            }
        }
    };

    let native_count = cursor.read_u32()?;
    for _ in 0..native_count {
        let name_len = cursor.read_u32()? as usize;
        let name = std::str::from_utf8(cursor.read_bytes(name_len)?)
            .map_err(|e| NodeError::BinaryDe(format!("native script name: {e}")))?
            .to_owned();
        let tlv_len = cursor.read_u32()? as usize;
        let tlv = cursor.read_bytes(tlv_len)?;
        table.insert(name, decode_native_entry(tlv)?);
    }
    if !cursor.at_end() {
        return Err(NodeError::BinaryDe(
            "scripts container has trailing bytes".to_string(),
        ));
    }
    Ok(table)
}

fn write_u32_len(out: &mut Vec<u8>, len: usize, label: &str) -> Result<(), NodeError> {
    let n =
        u32::try_from(len).map_err(|_| NodeError::BinarySer(format!("{label} exceeds 4 GiB")))?;
    out.extend_from_slice(&n.to_le_bytes());
    Ok(())
}

type ScriptPartitions = (toml::Table, Vec<(String, Vec<u8>)>);

/// Split a scripts table into its managed (TOML) and native (TLV) partitions.
#[cfg(feature = "scripting")]
fn partition_scripts(scripts: &toml::Table) -> Result<ScriptPartitions, NodeError> {
    let mut managed = toml::Table::new();
    let mut native = Vec::new();
    for (name, value) in scripts {
        match (crate::node_instance::is_native_script_name(name), value) {
            (true, toml::Value::Table(fields)) => {
                native.push((
                    name.clone(),
                    acacia_scripting_core::field_tlv::encode_toml_table(fields),
                ));
            }
            // A native entry that is not a table is malformed; keep it as TOML so
            // it round-trips rather than silently losing the authored data.
            _ => {
                managed.insert(name.clone(), value.clone());
            }
        }
    }
    Ok((managed, native))
}

/// Without the `scripting` feature there is no TLV codec, so the whole table
/// rides as TOML. A build in this configuration authors no native scripts, so
/// no native TLV entry is ever produced or expected.
#[cfg(not(feature = "scripting"))]
fn partition_scripts(scripts: &toml::Table) -> Result<ScriptPartitions, NodeError> {
    Ok((scripts.clone(), Vec::new()))
}

#[cfg(feature = "scripting")]
fn decode_native_entry(tlv: &[u8]) -> Result<toml::Value, NodeError> {
    acacia_scripting_core::field_tlv::decode_to_toml_table(tlv)
        .map(toml::Value::Table)
        .map_err(|e| NodeError::BinaryDe(format!("native script field payload: {e}")))
}

#[cfg(not(feature = "scripting"))]
fn decode_native_entry(_tlv: &[u8]) -> Result<toml::Value, NodeError> {
    Err(NodeError::BinaryDe(
        "native script field payloads require the `scripting` feature".to_string(),
    ))
}
