const VALUE_TAG_STRING: u8 = 0;
const VALUE_TAG_INTEGER: u8 = 1;
const VALUE_TAG_FLOAT: u8 = 2;
const VALUE_TAG_BOOLEAN: u8 = 3;
const VALUE_TAG_DATETIME: u8 = 4;
const VALUE_TAG_ARRAY: u8 = 5;
const VALUE_TAG_TABLE: u8 = 6;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
struct ValueStringCounts {
    counts: std::collections::HashMap<String, usize>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl ValueStringCounts {
    fn new() -> Self {
        Self {
            counts: std::collections::HashMap::new(),
        }
    }

    fn count_value(&mut self, value: &acacia_binary::Value) {
        match value {
            acacia_binary::Value::String(text) | acacia_binary::Value::Datetime(text) => {
                self.count_text(text);
            }
            acacia_binary::Value::Array(values) => {
                for value in values {
                    self.count_value(value);
                }
            }
            acacia_binary::Value::Table(table) => self.count_table(table),
            acacia_binary::Value::Integer(_)
            | acacia_binary::Value::Float(_)
            | acacia_binary::Value::Boolean(_) => {}
        }
    }

    fn count_table(&mut self, table: &acacia_binary::Table) {
        for (key, value) in table {
            self.count_text(key);
            self.count_value(value);
        }
    }

    fn count_text(&mut self, text: &str) {
        let count = self.counts.entry(text.to_string()).or_default();
        *count = count.saturating_add(1);
    }

    fn should_intern(&self, text: &str) -> bool {
        let occurrences = self.counts.get(text).copied().unwrap_or(0);
        occurrences
            .saturating_sub(1)
            .checked_mul(text.len())
            .is_none_or(|bytes| bytes > 5)
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn encode_packed_value(
    value: &acacia_binary::Value,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<Vec<u8>, NodeError> {
    let mut output = Vec::new();
    write_packed_value(&mut output, value, counts, entries)?;
    Ok(output)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_packed_value(
    output: &mut Vec<u8>,
    value: &acacia_binary::Value,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<(), NodeError> {
    match value {
        acacia_binary::Value::String(text) => {
            output.push(VALUE_TAG_STRING);
            write_packed_text(output, text, counts, entries)?;
        }
        acacia_binary::Value::Integer(value) => {
            output.push(VALUE_TAG_INTEGER);
            output.extend_from_slice(&value.to_le_bytes());
        }
        acacia_binary::Value::Float(value) => {
            output.push(VALUE_TAG_FLOAT);
            output.extend_from_slice(&value.to_le_bytes());
        }
        acacia_binary::Value::Boolean(value) => {
            output.push(VALUE_TAG_BOOLEAN);
            output.push(u8::from(*value));
        }
        acacia_binary::Value::Datetime(text) => {
            output.push(VALUE_TAG_DATETIME);
            write_packed_text(output, text, counts, entries)?;
        }
        acacia_binary::Value::Array(values) => {
            output.push(VALUE_TAG_ARRAY);
            write_value_count(output, values.len(), "array")?;
            for value in values {
                write_packed_value(output, value, counts, entries)?;
            }
        }
        acacia_binary::Value::Table(table) => {
            output.push(VALUE_TAG_TABLE);
            write_value_count(output, table.len(), "table")?;
            for (key, value) in table {
                write_packed_text(output, key, counts, entries)?;
                write_packed_value(output, value, counts, entries)?;
            }
        }
    }
    Ok(())
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_value_count(output: &mut Vec<u8>, len: usize, label: &str) -> Result<(), NodeError> {
    let len = u32::try_from(len)
        .map_err(|_| NodeError::BinarySer(format!("{label} has more than u32::MAX values")))?;
    output.extend_from_slice(&len.to_le_bytes());
    Ok(())
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_packed_text(
    output: &mut Vec<u8>,
    text: &str,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<(), NodeError> {
    if counts.should_intern(text) {
        let index = entries.add(text)?;
        if index >= VALUE_REFERENCE_BIT {
            return Err(NodeError::BinarySer(
                "interned value entry index must be less than 2^31".to_string(),
            ));
        }
        output.extend_from_slice(&(index | VALUE_REFERENCE_BIT).to_le_bytes());
        return Ok(());
    }

    let len = u32::try_from(text.len()).map_err(|_| {
        NodeError::BinarySer("inline string length exceeds u32::MAX".to_string())
    })?;
    if len >= VALUE_REFERENCE_BIT {
        return Err(NodeError::BinarySer(
            "inline string length must be less than 2^31".to_string(),
        ));
    }
    output.extend_from_slice(&len.to_le_bytes());
    output.extend_from_slice(text.as_bytes());
    Ok(())
}

fn decode_packed_value(
    bytes: &[u8],
    entries: &Entries<'_>,
) -> Result<acacia_binary::Value, String> {
    let mut cursor = ValueCursor::new(bytes);
    let value = cursor.read_value(entries)?;
    if !cursor.at_end() {
        return Err(format!(
            "byte {}: {} trailing byte(s) after complete value",
            cursor.position(),
            bytes.len() - cursor.position()
        ));
    }
    Ok(value)
}

struct ValueCursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> ValueCursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn at_end(&self) -> bool {
        self.position == self.bytes.len()
    }

    fn position(&self) -> usize {
        self.position
    }

    fn read_value(&mut self, entries: &Entries<'_>) -> Result<acacia_binary::Value, String> {
        let tag_position = self.position;
        let tag = self.read_u8("value tag")?;
        match tag {
            VALUE_TAG_STRING => Ok(acacia_binary::Value::String(self.read_text(entries)?)),
            VALUE_TAG_INTEGER => Ok(acacia_binary::Value::Integer(self.read_i64("integer")?)),
            VALUE_TAG_FLOAT => Ok(acacia_binary::Value::Float(self.read_f64("float")?)),
            VALUE_TAG_BOOLEAN => Ok(acacia_binary::Value::Boolean(self.read_bool()?)),
            VALUE_TAG_DATETIME => Ok(acacia_binary::Value::Datetime(self.read_text(entries)?)),
            VALUE_TAG_ARRAY => {
                let len = self.read_u32("array length")?;
                let mut values = Vec::new();
                for _ in 0..len {
                    values.push(self.read_value(entries)?);
                }
                Ok(acacia_binary::Value::Array(values))
            }
            VALUE_TAG_TABLE => {
                let len = self.read_u32("table length")?;
                let mut table = acacia_binary::Table::new();
                let mut previous_key: Option<String> = None;
                for _ in 0..len {
                    let key_position = self.position;
                    let key = self.read_text(entries)?;
                    if previous_key
                        .as_ref()
                        .is_some_and(|previous| key.as_str() <= previous.as_str())
                    {
                        return Err(format!(
                            "byte {key_position}: table keys are duplicate or not strictly sorted"
                        ));
                    }
                    previous_key = Some(key.clone());
                    table.insert(key, self.read_value(entries)?);
                }
                Ok(acacia_binary::Value::Table(table))
            }
            other => Err(format!(
                "byte {tag_position}: unknown value tag {other}"
            )),
        }
    }

    fn read_text(&mut self, entries: &Entries<'_>) -> Result<String, String> {
        let length_position = self.position;
        let encoded = self.read_u32("string length or entry index")?;
        let bytes = if encoded & VALUE_REFERENCE_BIT == 0 {
            let len = usize::try_from(encoded).map_err(|_| {
                format!("byte {length_position}: inline string length is not addressable")
            })?;
            self.read_bytes(len, "inline string")?
        } else {
            let index = encoded & VALUE_REFERENCE_MASK;
            entries
                .resolve(index)
                .map_err(|error| format!("byte {length_position}: {error}"))?
        };
        core::str::from_utf8(bytes)
            .map(ToString::to_string)
            .map_err(|error| format!("byte {length_position}: string is not UTF-8: {error}"))
    }

    fn read_bool(&mut self) -> Result<bool, String> {
        let position = self.position;
        match self.read_u8("boolean")? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(format!("byte {position}: invalid boolean byte {value}")),
        }
    }

    fn read_u8(&mut self, label: &str) -> Result<u8, String> {
        Ok(self.read_bytes(1, label)?[0])
    }

    fn read_u32(&mut self, label: &str) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.read_bytes(4, label)?.try_into().unwrap(),
        ))
    }

    fn read_i64(&mut self, label: &str) -> Result<i64, String> {
        Ok(i64::from_le_bytes(
            self.read_bytes(8, label)?.try_into().unwrap(),
        ))
    }

    fn read_f64(&mut self, label: &str) -> Result<f64, String> {
        Ok(f64::from_le_bytes(
            self.read_bytes(8, label)?.try_into().unwrap(),
        ))
    }

    fn read_bytes(&mut self, len: usize, label: &str) -> Result<&'a [u8], String> {
        let start = self.position;
        let end = start
            .checked_add(len)
            .ok_or_else(|| format!("byte {start}: {label} range overflows"))?;
        let bytes = self.bytes.get(start..end).ok_or_else(|| {
            format!(
                "byte {start}: truncated {label}; need {len} byte(s), have {}",
                self.bytes.len().saturating_sub(start)
            )
        })?;
        self.position = end;
        Ok(bytes)
    }
}
