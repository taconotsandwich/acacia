const RUST_PREFIX: &str = "script://Rust/";

const fn needs_prefix(name: &str) -> bool {
    let bytes = name.as_bytes();
    let uri = b"script://";
    let mut canonical = bytes.len() >= uri.len();
    let mut i = 0;
    while canonical && i < uri.len() {
        canonical = bytes[i] == uri[i];
        i += 1;
    }
    if canonical {
        return false;
    }
    i = 1;
    while i < bytes.len() {
        if bytes[i - 1] == b':' && bytes[i] == b':' {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(feature = "std")]
pub fn inspector_attribute_key(name: &str) -> alloc::string::String {
    if needs_prefix(name) {
        alloc::format!("{RUST_PREFIX}{name}")
    } else {
        name.into()
    }
}

#[cfg(feature = "plugin")]
pub const fn field_drawer_identity(name: &str) -> u128 {
    let mut hash = 0x6c62272e07bb014262b821756295c58d;
    if needs_prefix(name) {
        hash = extend(hash, RUST_PREFIX.as_bytes());
    }
    extend(hash, name.as_bytes())
}

#[cfg(feature = "plugin")]
const fn extend(mut hash: u128, bytes: &[u8]) -> u128 {
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u128;
        hash = hash.wrapping_mul(0x0000000001000000000000000000013b);
        i += 1;
    }
    hash
}
