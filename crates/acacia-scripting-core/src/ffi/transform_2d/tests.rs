use super::*;

#[cfg(test)]
mod tests {
    include!("tests/local_support.rs");
    include!("tests/local_batches.rs");
    include!("tests/local_overlay.rs");
    include!("tests/dimensions.rs");
}

include!("tests/world_space.rs");
