#![forbid(unsafe_code)]

#[used]
static RETAIN_HTTP_EXPORTS: fn() = acacia_http_server_ffi::retain_domain_ffi_exports;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
