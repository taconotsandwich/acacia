#[cfg(test)]
mod tests {
    use super::*;
    use glam::UVec2;

    include!("tests/common.rs");
    include!("tests/core.rs");
    include!("tests/properties.rs");
    include!("tests/derived.rs");
    include!("tests/required_payloads.rs");
}
