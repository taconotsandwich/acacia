#[cfg(test)]
mod tests {
    use super::*;
    include!("tests/common.rs");
    include!("tests/core.rs");
    include!("tests/properties.rs");
    include!("tests/derived.rs");
    include!("tests/required_chunks.rs");
}
