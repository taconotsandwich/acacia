fn encode_dictionary_payload(
    payload: &[u8],
    index: &HashCollectionIndex,
    replacement: Option<(usize, &[u8])>,
    append: Option<(&[u8], &[u8])>,
    remove: Option<usize>,
) -> Result<Vec<u8>, HashCollectionError> {
    let count = index
        .entries
        .len()
        .checked_add(usize::from(append.is_some()))
        .and_then(|count| count.checked_sub(usize::from(remove.is_some())))
        .and_then(|count| i32::try_from(count).ok())
        .ok_or(HashCollectionError::MalformedPayload)?;
    let mut bytes = Vec::with_capacity(payload.len());
    bytes.extend_from_slice(&count.to_le_bytes());
    for (entry_index, entry) in index.entries.iter().enumerate() {
        if remove == Some(entry_index) {
            continue;
        }
        bytes.extend_from_slice(
            payload
                .get(entry.key.clone())
                .ok_or(HashCollectionError::MalformedPayload)?,
        );
        if let Some((replacement_index, replacement)) = replacement {
            if replacement_index == entry_index {
                bytes.extend_from_slice(replacement);
                continue;
            }
        }
        let value = entry
            .value
            .clone()
            .ok_or(HashCollectionError::MalformedPayload)?;
        bytes.extend_from_slice(
            payload
                .get(value)
                .ok_or(HashCollectionError::MalformedPayload)?,
        );
    }
    if let Some((key, value)) = append {
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(value);
    }
    Ok(bytes)
}

fn encode_set_payload(
    payload: &[u8],
    index: &HashCollectionIndex,
    append: Option<&[u8]>,
    remove: Option<usize>,
) -> Result<Vec<u8>, HashCollectionError> {
    let count = index
        .entries
        .len()
        .checked_add(usize::from(append.is_some()))
        .and_then(|count| count.checked_sub(usize::from(remove.is_some())))
        .and_then(|count| i32::try_from(count).ok())
        .ok_or(HashCollectionError::MalformedPayload)?;
    let mut bytes = Vec::with_capacity(payload.len());
    bytes.extend_from_slice(&count.to_le_bytes());
    for (entry_index, entry) in index.entries.iter().enumerate() {
        if remove == Some(entry_index) {
            continue;
        }
        bytes.extend_from_slice(
            payload
                .get(entry.key.clone())
                .ok_or(HashCollectionError::MalformedPayload)?,
        );
    }
    if let Some(element) = append {
        bytes.extend_from_slice(element);
    }
    Ok(bytes)
}

