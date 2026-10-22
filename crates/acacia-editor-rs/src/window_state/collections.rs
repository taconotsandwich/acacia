use super::*;
impl<T: WindowStateValue> WindowStateValue for Vec<T> {
    fn state_schema() -> String {
        format!("Vec<{}>", T::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        if self.len() > MAX_ITEMS {
            return Err("Too many collection state values".into());
        }
        let mut bytes = (self.len() as u32).to_le_bytes().to_vec();
        for value in self {
            push(&mut bytes, &value.encode_state()?)?;
        }
        Ok(bytes)
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = Reader(bytes);
        let count = reader.count()?;
        if count > MAX_ITEMS {
            return Err("Too many collection state values".into());
        }
        let mut values = Vec::new();
        for _ in 0..count {
            values.push(T::decode_state(reader.blob()?)?);
        }
        reader.finish()?;
        Ok(values)
    }
}
impl<T: WindowStateValue, const N: usize> WindowStateValue for [T; N] {
    fn state_schema() -> String {
        format!("[{};{N}]", T::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        let mut bytes = vec![];
        for value in self {
            push(&mut bytes, &value.encode_state()?)?;
        }
        Ok(bytes)
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = Reader(bytes);
        let mut values = Vec::new();
        for _ in 0..N {
            values.push(T::decode_state(reader.blob()?)?);
        }
        reader.finish()?;
        values
            .try_into()
            .map_err(|_| "Invalid array state length".into())
    }
}
impl<T: WindowStateValue> WindowStateValue for Box<T> {
    fn state_schema() -> String {
        format!("Box<{}>", T::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        (**self).encode_state()
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        T::decode_state(bytes).map(Box::new)
    }
}
impl<K: WindowStateValue, V: WindowStateValue> WindowStateValue for (K, V) {
    fn state_schema() -> String {
        format!("({}, {})", K::state_schema(), V::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        let mut bytes = vec![];
        push(&mut bytes, &self.0.encode_state()?)?;
        push(&mut bytes, &self.1.encode_state()?)?;
        Ok(bytes)
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = Reader(bytes);
        let value = (
            K::decode_state(reader.blob()?)?,
            V::decode_state(reader.blob()?)?,
        );
        reader.finish()?;
        Ok(value)
    }
}
impl<K: WindowStateValue + Ord, V: WindowStateValue> WindowStateValue for BTreeMap<K, V> {
    fn state_schema() -> String {
        format!("Map<{},{}>", K::state_schema(), V::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        encode_pairs(self.iter())
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let values = Vec::<(K, V)>::decode_state(bytes)?;
        let count = values.len();
        let map: Self = values.into_iter().collect();
        if map.len() != count {
            return Err("Duplicate state map key".into());
        }
        Ok(map)
    }
}
impl<K: WindowStateValue + Eq + Hash, V: WindowStateValue, S: BuildHasher + Default>
    WindowStateValue for HashMap<K, V, S>
{
    fn state_schema() -> String {
        format!("Map<{},{}>", K::state_schema(), V::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        encode_pairs(self.iter())
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let values = Vec::<(K, V)>::decode_state(bytes)?;
        let count = values.len();
        let map: Self = values.into_iter().collect();
        if map.len() != count {
            return Err("Duplicate state map key".into());
        }
        Ok(map)
    }
}
fn encode_pairs<'a, K: WindowStateValue + 'a, V: WindowStateValue + 'a>(
    values: impl ExactSizeIterator<Item = (&'a K, &'a V)>,
) -> Result<Vec<u8>, String> {
    if values.len() > MAX_ITEMS {
        return Err("Too many state map entries".into());
    }
    let mut pairs = vec![];
    for (key, value) in values {
        let mut pair = vec![];
        push(&mut pair, &key.encode_state()?)?;
        push(&mut pair, &value.encode_state()?)?;
        pairs.push(pair);
    }
    pairs.sort();
    let mut bytes = (pairs.len() as u32).to_le_bytes().to_vec();
    for pair in pairs {
        push(&mut bytes, &pair)?;
    }
    Ok(bytes)
}
impl<T: WindowStateValue + Ord> WindowStateValue for BTreeSet<T> {
    fn state_schema() -> String {
        format!("Set<{}>", T::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        encode_set(self.iter())
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let values = Vec::<T>::decode_state(bytes)?;
        let count = values.len();
        let set: Self = values.into_iter().collect();
        if set.len() != count {
            return Err("Duplicate state set value".into());
        }
        Ok(set)
    }
}
impl<T: WindowStateValue + Eq + Hash, S: BuildHasher + Default> WindowStateValue for HashSet<T, S> {
    fn state_schema() -> String {
        format!("Set<{}>", T::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        encode_set(self.iter())
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        let values = Vec::<T>::decode_state(bytes)?;
        let count = values.len();
        let set: Self = values.into_iter().collect();
        if set.len() != count {
            return Err("Duplicate state set value".into());
        }
        Ok(set)
    }
}
fn encode_set<'a, T: WindowStateValue + 'a>(
    values: impl ExactSizeIterator<Item = &'a T>,
) -> Result<Vec<u8>, String> {
    if values.len() > MAX_ITEMS {
        return Err("Too many state set entries".into());
    }
    let mut values = values
        .map(WindowStateValue::encode_state)
        .collect::<Result<Vec<_>, _>>()?;
    values.sort();
    let mut bytes = (values.len() as u32).to_le_bytes().to_vec();
    for value in values {
        push(&mut bytes, &value)?;
    }
    Ok(bytes)
}
