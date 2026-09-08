use super::{ParseError, ParseResult};

/// A bounded MSB-first reader for AV1's `f(n)`, `uvlc()`, and `ns(n)` values.
pub(super) struct BitReader<'a> {
    bytes: &'a [u8],
    bit_position: usize,
}

impl<'a> BitReader<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            bit_position: 0,
        }
    }

    pub(super) fn at(
        bytes: &'a [u8],
        bit_position: usize,
        field: &'static str,
    ) -> ParseResult<Self> {
        if bit_position > bytes.len().saturating_mul(8) {
            return Err(ParseError::Truncated { field });
        }
        Ok(Self {
            bytes,
            bit_position,
        })
    }

    pub(super) fn bit(&mut self, field: &'static str) -> ParseResult<bool> {
        Ok(self.bits(1, field)? != 0)
    }

    pub(super) fn bits(&mut self, count: u8, field: &'static str) -> ParseResult<u32> {
        if count > 32 {
            return Err(ParseError::InvalidField {
                field,
                detail: format!("requested {count} bits; the reader supports at most 32"),
            });
        }
        let end = self
            .bit_position
            .checked_add(usize::from(count))
            .ok_or(ParseError::Truncated { field })?;
        if end > self.bytes.len().saturating_mul(8) {
            return Err(ParseError::Truncated { field });
        }

        let mut value = 0_u32;
        for position in self.bit_position..end {
            let byte = self.bytes[position / 8];
            let shift = 7 - position % 8;
            value = (value << 1) | u32::from((byte >> shift) & 1);
        }
        self.bit_position = end;
        Ok(value)
    }

    pub(super) fn signed_bits(&mut self, count: u8, field: &'static str) -> ParseResult<i32> {
        let value = self.bits(count, field)?;
        if count == 0 {
            return Ok(0);
        }
        let sign_bit = 1_u32 << (count - 1);
        if value & sign_bit == 0 {
            Ok(value as i32)
        } else {
            Ok((i64::from(value) - (1_i64 << count)) as i32)
        }
    }

    /// Reads the AV1 `uvlc()` syntax from specification section 4.10.3.
    pub(super) fn uvlc(&mut self, field: &'static str) -> ParseResult<u32> {
        let mut leading_zeroes = 0_u8;
        while !self.bit(field)? {
            leading_zeroes += 1;
            if leading_zeroes >= 32 {
                return Err(ParseError::InvalidField {
                    field,
                    detail: "uvlc value exceeds 32 bits".to_owned(),
                });
            }
        }
        if leading_zeroes == 0 {
            return Ok(0);
        }
        let suffix = self.bits(leading_zeroes, field)?;
        Ok(((1_u32 << leading_zeroes) - 1) + suffix)
    }

    /// Reads the AV1 non-symmetric `ns(n)` syntax from section 4.10.6.
    pub(super) fn ns(&mut self, n: u32, field: &'static str) -> ParseResult<u32> {
        if n <= 1 {
            return Ok(0);
        }
        let width = 32 - n.leading_zeros();
        let m = (1_u32 << width) - n;
        let value = self.bits((width - 1) as u8, field)?;
        if value < m {
            Ok(value)
        } else {
            Ok((value << 1) - m + u32::from(self.bit(field)?))
        }
    }

    /// Reads `decode_signed_subexp_with_ref()` from section 4.10.8.
    pub(super) fn signed_subexp_with_ref(
        &mut self,
        reference: i32,
        bits: u8,
        field: &'static str,
    ) -> ParseResult<i32> {
        // AV1 section 4.10.8 defines an inclusive signed range
        // `[-2^bits, 2^bits]`, hence the extra symbol beyond `2 * 2^bits`.
        let offset = 1_u32
            .checked_shl(u32::from(bits))
            .ok_or(ParseError::InvalidField {
                field,
                detail: format!("signed subexponential width {bits} is too large"),
            })?;
        let symbol_count = offset
            .checked_mul(2)
            .and_then(|count| count.checked_add(1))
            .ok_or(ParseError::InvalidField {
                field,
                detail: format!("signed subexponential width {bits} exceeds u32"),
            })?;
        let centered_reference = i64::from(reference) + i64::from(offset);
        let centered_reference =
            u32::try_from(centered_reference).map_err(|_| ParseError::InvalidField {
                field,
                detail: format!("reference {reference} is outside the signed symbol range"),
            })?;
        let value = self.subexp_with_ref(centered_reference, symbol_count, field)?;
        i32::try_from(i64::from(value) - i64::from(offset)).map_err(|_| ParseError::InvalidField {
            field,
            detail: "decoded signed subexponential value exceeds i32".to_owned(),
        })
    }

    fn subexp_with_ref(&mut self, reference: u32, n: u32, field: &'static str) -> ParseResult<u32> {
        if reference >= n {
            return Err(ParseError::InvalidField {
                field,
                detail: format!("reference {reference} is outside 0..{n}"),
            });
        }
        let value = self.subexp(n, 3, field)?;
        if reference.saturating_mul(2) <= n {
            Ok(inverse_recenter(reference, value))
        } else {
            let maximum = n - 1;
            maximum
                .checked_sub(inverse_recenter(maximum - reference, value))
                .ok_or(ParseError::InvalidField {
                    field,
                    detail: "recentered value exceeds the symbol range".to_owned(),
                })
        }
    }

    fn subexp(&mut self, n: u32, k: u8, field: &'static str) -> ParseResult<u32> {
        let mut index = 0_u8;
        let mut value = 0_u32;
        loop {
            let width = if index == 0 { k } else { k + index - 1 };
            let bucket = 1_u32
                .checked_shl(u32::from(width))
                .ok_or(ParseError::InvalidField {
                    field,
                    detail: format!("subexponential bucket width {width} is too large"),
                })?;
            if n <= value.saturating_add(bucket.saturating_mul(3)) {
                return Ok(value + self.ns(n - value, field)?);
            }
            if !self.bit(field)? {
                return Ok(value + self.bits(width, field)?);
            }
            value += bucket;
            index += 1;
        }
    }

    pub(super) const fn bit_position(&self) -> usize {
        self.bit_position
    }

    pub(super) fn byte_position(&self) -> usize {
        self.bit_position.div_ceil(8)
    }

    pub(super) fn trailing_bits(&mut self, field: &'static str) -> ParseResult<()> {
        if !self.bit(field)? {
            return Err(ParseError::InvalidField {
                field,
                detail: "obu_trailing_bit is zero".to_owned(),
            });
        }
        while !self.bit_position.is_multiple_of(8) {
            if self.bit(field)? {
                return Err(ParseError::InvalidField {
                    field,
                    detail: "non-zero obu_trailing_bit padding".to_owned(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn parse_subexp_for_test(bytes: &[u8], n: u32, k: u8) -> ParseResult<(u32, usize)> {
    let mut bits = BitReader::new(bytes);
    let value = bits.subexp(n, k, "test subexp")?;
    Ok((value, bits.bit_position()))
}

#[cfg(test)]
pub(super) fn parse_signed_subexp_for_test(
    bytes: &[u8],
    reference: i32,
    bits_count: u8,
) -> ParseResult<i32> {
    BitReader::new(bytes).signed_subexp_with_ref(reference, bits_count, "test signed subexp")
}

fn inverse_recenter(reference: u32, value: u32) -> u32 {
    if value > reference.saturating_mul(2) {
        value
    } else if value & 1 == 0 {
        reference + (value >> 1)
    } else {
        reference - ((value + 1) >> 1)
    }
}
