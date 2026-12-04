use super::MemoryReservation;
use std::borrow::Cow;
use std::fmt::Write;

pub fn message(
    error: &crate::AudioError,
    owner: &MemoryReservation,
    fallback: &'static str,
) -> (Cow<'static, str>, Option<MemoryReservation>) {
    let mut size = Length(0);
    if write!(&mut size, "{error}").is_err() {
        return (Cow::Borrowed(fallback), None);
    }
    let Ok(storage) = owner.reserve_additional(size.0 as u64) else {
        return (Cow::Borrowed(fallback), None);
    };
    let mut text = String::with_capacity(size.0);
    write!(&mut text, "{error}").expect("writing audio error text to a String");
    (Cow::Owned(text), Some(storage))
}

struct Length(usize);

impl Write for Length {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0 = self.0.checked_add(text.len()).ok_or(std::fmt::Error)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/memory_error.rs"]
mod tests;
