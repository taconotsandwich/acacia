//! The crate's one integration test binary.

#[cfg(unix)]
mod audio_processor_abi;
#[cfg(feature = "ui")]
mod cli;
mod managed_abi_contract;

#[path = "../../src/tests/checkout.rs"]
mod checkout;
