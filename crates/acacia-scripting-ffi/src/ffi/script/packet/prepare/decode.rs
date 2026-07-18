fn decode_body(
    view: &PacketView<'_>,
    source: PrepareSourceRecord,
) -> PacketResult<(Vec<DecodedPatch>, Vec<DecodedNode>)> {
    let patch_records = view.records::<MutationPatch>(
        source.patches_offset,
        source.patch_count,
        "PREPARE patches",
    )?;
    if patch_records
        .windows(2)
        .any(|pair| pair[0].field_id >= pair[1].field_id)
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE patch field IDs must be unique and ascending",
        ));
    }
    if patch_records
        .iter()
        .any(|patch| patch.flags != PATCH_FLAG_DETACHED_REFERENCE_IDS)
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE patches require detached-reference encoding",
        ));
    }
    let node_records = view.records::<AdoptionNode>(
        source.nodes_offset,
        source.node_count,
        "PREPARE adoption nodes",
    )?;
    let field_records = view.records::<AdoptionField>(
        source.node_fields_offset,
        source.node_field_count,
        "PREPARE adoption fields",
    )?;

    let mut ranges = vec![
        WireRange::records::<MutationPatch>(
            source.patches_offset,
            source.patch_count,
            "PREPARE patches",
        )?,
        WireRange::records::<AdoptionNode>(
            source.nodes_offset,
            source.node_count,
            "PREPARE adoption nodes",
        )?,
        WireRange::records::<AdoptionField>(
            source.node_fields_offset,
            source.node_field_count,
            "PREPARE adoption fields",
        )?,
    ];
    for patch in &patch_records {
        ranges.push(WireRange::bytes(
            patch.replacement_offset,
            patch.replacement_length,
            "PREPARE patch replacement",
        )?);
    }
    let mut field_cursor = 0usize;
    for (node_index, node) in node_records.iter().enumerate() {
        if node.local_reference_id != u32::try_from(node_index + 1).unwrap_or(u32::MAX)
            || node.dynamic_start as usize != field_cursor
        {
            return Err(PacketFailure::new(
                PacketStatus::InvalidPacket,
                "PREPARE adoption nodes must use dense local IDs and field ranges",
            ));
        }
        let field_end = field_cursor
            .checked_add(node.dynamic_count as usize)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::LimitExceeded, "adoption field range overflow")
            })?;
        let fields = field_records.get(field_cursor..field_end).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::InvalidPacket,
                "PREPARE adoption field range exceeds its flattened fields",
            )
        })?;
        if fields
            .iter()
            .any(|field| field.local_reference_id != node.local_reference_id || field.flags != 0)
            || fields
                .windows(2)
                .any(|pair| pair[0].field_id >= pair[1].field_id)
        {
            return Err(PacketFailure::new(
                PacketStatus::InvalidPacket,
                "PREPARE adoption fields are not canonical for their node",
            ));
        }
        field_cursor = field_end;
    }
    if field_cursor != field_records.len() {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE adoption fields are not owned by exactly one node",
        ));
    }
    for node in &node_records {
        ranges.push(WireRange::bytes(
            node.fixed_offset,
            node.fixed_length,
            "PREPARE adoption fixed bytes",
        )?);
        let start = node.dynamic_start as usize;
        let end = start + node.dynamic_count as usize;
        for field in &field_records[start..end] {
            ranges.push(WireRange::bytes(
                field.data_offset,
                field.data_length,
                "PREPARE adoption field bytes",
            )?);
        }
    }
    if ranges
        .iter()
        .filter(|range| range.length() != 0)
        .map(|range| range.offset())
        .collect::<Vec<_>>()
        .windows(2)
        .any(|pair| pair[0] >= pair[1])
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE nested ranges are not in canonical wire order",
        ));
    }
    view.validate_canonical_subranges(
        WireRange::bytes(
            view.header().payload_offset,
            view.header().payload_length,
            "PREPARE payload",
        )?,
        &ranges,
    )?;

    let patches = patch_records
        .into_iter()
        .map(|wire| {
            Ok(DecodedPatch {
                replacement: view
                    .byte_range(
                        wire.replacement_offset,
                        wire.replacement_length,
                        "PREPARE patch replacement",
                    )?
                    .to_vec(),
                wire,
            })
        })
        .collect::<PacketResult<Vec<_>>>()?;
    let mut nodes = Vec::with_capacity(node_records.len());
    for wire in node_records {
        let start = wire.dynamic_start as usize;
        let end = start + wire.dynamic_count as usize;
        let fields = field_records[start..end]
            .iter()
            .copied()
            .map(|field| {
                Ok(DecodedNodeField {
                    data: view
                        .byte_range(
                            field.data_offset,
                            field.data_length,
                            "PREPARE adoption field bytes",
                        )?
                        .to_vec(),
                    wire: field,
                })
            })
            .collect::<PacketResult<Vec<_>>>()?;
        nodes.push(DecodedNode {
            fixed: view
                .byte_range(
                    wire.fixed_offset,
                    wire.fixed_length,
                    "PREPARE adoption fixed bytes",
                )?
                .to_vec(),
            fields,
            wire,
        });
    }
    let staged_owner_bytes = patches
        .iter()
        .map(|patch| patch.replacement.len())
        .chain(nodes.iter().flat_map(|node| {
            std::iter::once(node.fixed.len())
                .chain(node.fields.iter().map(|field| field.data.len()))
        }))
        .try_fold(0usize, |total, bytes| total.checked_add(bytes))
        .ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::LimitExceeded,
                "PREPARE owner byte total overflow",
            )
        })?;
    ensure_owner_payload_bytes(staged_owner_bytes)
        .map_err(|error| PacketFailure::new(PacketStatus::LimitExceeded, error.to_string()))?;
    Ok((patches, nodes))
}

