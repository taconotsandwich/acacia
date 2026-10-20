use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasher, Hash};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_ITEMS: usize = 1_000_000;

#[diagnostic::on_unimplemented(
    message = "Unsupported editor window state field shape",
    note = "Use a supported value or an #[editor_serializable] owned data type; paths, handles, pointers and callbacks cannot be saved"
)]
pub trait WindowStateValue: Sized {
    fn state_schema() -> String;
    fn encode_state(&self) -> Result<Vec<u8>, String>;
    fn decode_state(bytes: &[u8]) -> Result<Self, String>;
}

#[doc(hidden)]
#[derive(Default)]
pub struct WindowFieldsWriter(BTreeMap<String, (String, Vec<u8>)>);
impl WindowFieldsWriter {
    pub fn field<T: WindowStateValue>(&mut self, name: &str, value: &T) -> Result<(), String> {
        self.0
            .insert(name.into(), (T::state_schema(), value.encode_state()?));
        Ok(())
    }
    pub fn finish(self) -> Result<Vec<u8>, String> {
        let mut bytes = b"ARWF\x01\x00".to_vec();
        bytes.extend((self.0.len() as u32).to_le_bytes());
        for (name, (schema, value)) in self.0 {
            push(&mut bytes, name.as_bytes())?;
            push(&mut bytes, schema.as_bytes())?;
            push(&mut bytes, &value)?;
        }
        Ok(bytes)
    }
}

#[doc(hidden)]
pub struct WindowFieldsReader<'a>(BTreeMap<&'a str, (&'a str, &'a [u8])>);
impl<'a> WindowFieldsReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, String> {
        let mut reader = Reader(bytes);
        if reader.take(6)? != b"ARWF\x01\x00" {
            return Err("Unsupported Rust window field codec version".into());
        }
        let count = reader.count()?;
        if count > 4096 {
            return Err("Too many Rust window fields".into());
        }
        let mut fields = BTreeMap::new();
        for _ in 0..count {
            let name = reader.text()?;
            let schema = reader.text()?;
            let value = reader.blob()?;
            if fields.insert(name, (schema, value)).is_some() {
                return Err("Duplicate Rust window field".into());
            }
        }
        reader.finish()?;
        Ok(Self(fields))
    }
    pub fn field<T: WindowStateValue>(&self, name: &str) -> Result<Option<T>, String> {
        self.0
            .get(name)
            .filter(|(schema, _)| *schema == T::state_schema())
            .map(|(_, value)| T::decode_state(value))
            .transpose()
    }
    pub fn required<T: WindowStateValue>(&self, name: &str) -> Result<T, String> {
        self.field(name)?
            .ok_or_else(|| format!("Missing or incompatible state member '{name}'"))
    }
}

fn push(bytes: &mut Vec<u8>, value: &[u8]) -> Result<(), String> {
    if bytes.len().saturating_add(value.len()).saturating_add(4) > MAX_BYTES {
        return Err("Rust window state is too large".into());
    }
    bytes.extend((value.len() as u32).to_le_bytes());
    bytes.extend(value);
    Ok(())
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let (value, rest) = self
            .0
            .split_at_checked(length)
            .ok_or("Truncated Rust window state")?;
        self.0 = rest;
        Ok(value)
    }
    fn count(&mut self) -> Result<usize, String> {
        let count = u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize;
        if count > MAX_BYTES {
            return Err("Rust window state length exceeds its limit".into());
        }
        Ok(count)
    }
    fn blob(&mut self) -> Result<&'a [u8], String> {
        let length = self.count()?;
        self.take(length)
    }
    fn text(&mut self) -> Result<&'a str, String> {
        std::str::from_utf8(self.blob()?).map_err(|error| error.to_string())
    }
    fn finish(self) -> Result<(), String> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("Trailing Rust window state".into())
        }
    }
}
macro_rules! numbers {
    ($($ty:ty),*) => { $(impl WindowStateValue for $ty {
        fn state_schema() -> String { stringify!($ty).into() }
        fn encode_state(&self) -> Result<Vec<u8>, String> { Ok(self.to_le_bytes().to_vec()) }
        fn decode_state(bytes: &[u8]) -> Result<Self, String> { Ok(Self::from_le_bytes(bytes.try_into().map_err(|_| "Invalid numeric state field size")?)) }
    })* };
}
numbers!(u8, u16, u32, u64, u128, i8, i16, i32, i64, i128, f32, f64);
impl WindowStateValue for bool {
    fn state_schema() -> String {
        "bool".into()
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        Ok(vec![u8::from(*self)])
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        match bytes {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err("Invalid boolean state field".into()),
        }
    }
}
impl WindowStateValue for char {
    fn state_schema() -> String {
        "char".into()
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        (*self as u32).encode_state()
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        char::from_u32(u32::decode_state(bytes)?)
            .ok_or_else(|| "Invalid character state field".into())
    }
}
impl WindowStateValue for String {
    fn state_schema() -> String {
        "string".into()
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        if self.len() > MAX_BYTES {
            return Err("State string is too large".into());
        }
        Ok(self.as_bytes().to_vec())
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        String::from_utf8(bytes.to_vec()).map_err(|error| error.to_string())
    }
}
impl WindowStateValue for usize {
    fn state_schema() -> String {
        "usize64".into()
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        (*self as u64).encode_state()
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        usize::try_from(u64::decode_state(bytes)?).map_err(|error| error.to_string())
    }
}
impl WindowStateValue for isize {
    fn state_schema() -> String {
        "isize64".into()
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        (*self as i64).encode_state()
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        isize::try_from(i64::decode_state(bytes)?).map_err(|error| error.to_string())
    }
}
impl<T: WindowStateValue> WindowStateValue for Option<T> {
    fn state_schema() -> String {
        format!("Option<{}>", T::state_schema())
    }
    fn encode_state(&self) -> Result<Vec<u8>, String> {
        match self {
            None => Ok(vec![0]),
            Some(value) => {
                let mut bytes = vec![1];
                bytes.extend(value.encode_state()?);
                Ok(bytes)
            }
        }
    }
    fn decode_state(bytes: &[u8]) -> Result<Self, String> {
        match bytes {
            [0] => Ok(None),
            [1, rest @ ..] => T::decode_state(rest).map(Some),
            _ => Err("Invalid optional state field".into()),
        }
    }
}
mod collections;
mod values;
