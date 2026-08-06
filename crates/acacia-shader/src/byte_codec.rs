//! Shared binary cursor adapter over [`acacia_binary::binary_io`].

use core::marker::PhantomData;

use acacia_binary::binary_io::ByteReader;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::binary_io::ByteWriter;

pub(crate) trait CodecError: Sized {
    fn from_codec_message(reason: String) -> Self;
}

#[cfg(any(feature = "authoring", test))]
pub(crate) struct Writer<E> {
    inner: ByteWriter,
    _error: PhantomData<E>,
}

#[cfg(any(feature = "authoring", test))]
impl<E> Default for Writer<E> {
    fn default() -> Self {
        Self {
            inner: ByteWriter::new(),
            _error: PhantomData,
        }
    }
}

#[cfg(any(feature = "authoring", test))]
impl<E: CodecError> Writer<E> {
    pub(crate) fn into_vec(self) -> Vec<u8> {
        self.inner.into_vec()
    }

    pub(crate) fn bytes(&mut self, value: &[u8]) {
        self.inner.write_bytes(value);
    }

    pub(crate) fn u8(&mut self, value: u8) {
        self.inner.write_u8(value);
    }

    #[cfg(feature = "graph-authoring")]
    pub(crate) fn u16(&mut self, value: u16) {
        self.inner.write_u16(value);
    }

    pub(crate) fn u32(&mut self, value: u32) {
        self.inner.write_u32(value);
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.inner.write_u64(value);
    }

    #[cfg(feature = "compute")]
    pub(crate) fn usize(&mut self, value: usize, field: &'static str) -> Result<(), E> {
        self.inner
            .write_usize_u64(value, field)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn count(&mut self, value: usize, field: &'static str) -> Result<(), E> {
        self.inner
            .write_count(value, field)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn sized_bytes(&mut self, value: &[u8], field: &'static str) -> Result<(), E> {
        self.inner
            .write_sized_bytes_u64(value, field)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn string(&mut self, value: &str, _field: &'static str) -> Result<(), E> {
        self.inner
            .write_str32(value)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn optional_string(&mut self, value: Option<&str>, field: &'static str) -> Result<(), E> {
        match value {
            Some(value) => {
                self.u8(1);
                self.string(value, field)
            }
            None => {
                self.u8(0);
                Ok(())
            }
        }
    }
}

pub(crate) struct Reader<'a, E> {
    inner: ByteReader<'a>,
    _error: PhantomData<E>,
}

impl<'a, E: CodecError> Reader<'a, E> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self {
            inner: ByteReader::new(bytes),
            _error: PhantomData,
        }
    }

    pub(crate) fn bytes(&mut self, length: usize, field: &str) -> Result<&'a [u8], E> {
        self.inner
            .read_bytes(length)
            .map_err(|_| E::from_codec_message(format!("truncated {field}")))
    }

    pub(crate) fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], E> {
        self.inner
            .read_array::<N>()
            .map_err(|_| E::from_codec_message(format!("truncated {field}")))
    }

    pub(crate) fn u8(&mut self, field: &str) -> Result<u8, E> {
        self.inner
            .read_u8()
            .map_err(|_| E::from_codec_message(format!("truncated {field}")))
    }

    pub(crate) fn u16(&mut self, field: &str) -> Result<u16, E> {
        self.inner
            .read_u16()
            .map_err(|_| E::from_codec_message(format!("truncated {field}")))
    }

    pub(crate) fn u32(&mut self, field: &str) -> Result<u32, E> {
        self.inner
            .read_u32()
            .map_err(|_| E::from_codec_message(format!("truncated {field}")))
    }

    pub(crate) fn u64(&mut self, field: &str) -> Result<u64, E> {
        self.inner
            .read_u64()
            .map_err(|_| E::from_codec_message(format!("truncated {field}")))
    }

    #[cfg(feature = "compute")]
    pub(crate) fn usize(&mut self, field: &'static str) -> Result<usize, E> {
        self.inner
            .read_usize_u64(field)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn count(&mut self, field: &'static str, minimum_size: usize) -> Result<usize, E> {
        self.inner
            .read_count(minimum_size, field)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn sized_bytes(&mut self, field: &'static str) -> Result<&'a [u8], E> {
        self.inner
            .read_sized_bytes_u64(field)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn string(&mut self, field: &str) -> Result<String, E> {
        self.inner
            .read_str32()
            .map(str::to_owned)
            .map_err(|error| E::from_codec_message(format!("{field}: {error}")))
    }

    pub(crate) fn optional_string(&mut self, field: &str) -> Result<Option<String>, E> {
        match self.u8(field)? {
            0 => Ok(None),
            1 => self.string(field).map(Some),
            value => Err(E::from_codec_message(format!(
                "{field} has invalid presence tag {value}"
            ))),
        }
    }

    #[cfg(feature = "compute")]
    pub(crate) fn boolean(&mut self, field: &str) -> Result<bool, E> {
        self.inner
            .read_bool()
            .map_err(|error| E::from_codec_message(format!("{field}: {error}")))
    }

    pub(crate) fn zero(&mut self, length: usize, field: &'static str) -> Result<(), E> {
        self.inner
            .read_zero(length, field)
            .map_err(|error| E::from_codec_message(error.to_string()))
    }

    pub(crate) fn rest(&mut self) -> &'a [u8] {
        self.inner.take_rest()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}
