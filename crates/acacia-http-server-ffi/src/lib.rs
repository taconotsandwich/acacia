use acacia_http_server::HttpStats;

mod lifecycle;
mod pump;
mod request;
mod response;
mod support;

pub use self::lifecycle::{
    acacia_http_server_begin_stop, acacia_http_server_bound_address, acacia_http_server_clear_routes,
    acacia_http_server_launch_address, acacia_http_server_register_pump_callback, acacia_http_server_register_route,
    acacia_http_server_report_fatal_error, acacia_http_server_set_ready, acacia_http_server_start,
    acacia_http_server_stats, acacia_http_server_status, acacia_http_server_stop,
};
pub use self::request::{
    acacia_http_server_aborted_drain, acacia_http_server_complete, acacia_http_server_request_copy,
    acacia_http_server_request_probe,
};

pub const ACACIA_HTTP_SERVER_ABI: u32 = 0;

pub fn register() {
    struct Package;

    acacia_http_server::install_start_admission(|| {
        acacia_scripting_core::dispatch::enter_managed_play_service_start()
            .map(|admission| Box::new(admission) as Box<dyn std::any::Any>)
            .map_err(|error| acacia_http_server::HttpServerError::Runtime(error.to_string()))
    });
    acacia_scripting_ffi::package_hooks::register_schedule_hooks::<Package>(
        acacia_scripting_ffi::package_hooks::ScheduleHooks {
            after_signals: Some(pump::install),
            ..Default::default()
        },
    );
    retain_domain_ffi_exports();
}

pub type HttpPumpCallback = extern "C" fn() -> u32;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_abi() -> u32 {
    acacia_ffi_abi::guard(|| ACACIA_HTTP_SERVER_ABI)
}

#[allow(non_upper_case_globals)]
pub mod http_status {
    pub const AlreadyRunning: u32 = 200;
    pub const NotRunning: u32 = 201;
    pub const Backpressure: u32 = 202;
    pub const NoRequest: u32 = 203;
    pub const BufferTooSmall: u32 = 204;
    pub const RequestChanged: u32 = 205;
    pub const StaleCompletion: u32 = 206;
    pub const RouteConflict: u32 = 207;
    pub const BindFailed: u32 = 208;
    pub const InvalidResponse: u32 = 209;
    pub const HttpMissing: u32 = 210;
    pub const WorldUnavailable: u32 = 211;
    pub const Runtime: u32 = 212;
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiHttpLimits {
    pub max_request_target_bytes: u64,
    pub max_request_headers: u64,
    pub max_request_header_bytes: u64,
    pub max_request_body_bytes: u64,
    pub max_response_headers: u64,
    pub max_response_header_bytes: u64,
    pub max_response_body_bytes: u64,
    pub max_pending_requests: u64,
    pub max_pending_bytes: u64,
    pub max_connections: u64,
    pub max_concurrent_requests: u64,
    pub request_timeout_ms: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiHttpServerConfig {
    pub limits: FfiHttpLimits,
    pub shutdown_grace_ms: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiHttpStartInfo {
    pub generation: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiHttpServerStatus {
    pub state: u8,
    pub ready: u8,
    pub has_bound_addr: u8,
    pub reserved: [u8; 5],
    pub generation: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiHttpRequestProbe {
    pub generation: u64,
    pub request_id: u64,
    pub required_bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FfiHttpStats {
    pub generation: u64,
    pub accepted_connections: u64,
    pub active_connections: u64,
    pub rejected_connections: u64,
    pub received_requests: u64,
    pub accepted_requests: u64,
    pub completed_requests: u64,
    pub rejected_requests: u64,
    pub timed_out_requests: u64,
    pub aborted_requests: u64,
    pub request_bytes: u64,
    pub response_bytes: u64,
    pub active_requests: u64,
    pub pending_requests: u64,
    pub pending_bytes: u64,
    pub queued_requests: u64,
    pub peak_pending_requests: u64,
    pub peak_pending_bytes: u64,
}

impl From<HttpStats> for FfiHttpStats {
    fn from(stats: HttpStats) -> Self {
        Self {
            generation: stats.generation,
            accepted_connections: stats.accepted_connections,
            active_connections: stats.active_connections,
            rejected_connections: stats.rejected_connections,
            received_requests: stats.received_requests,
            accepted_requests: stats.accepted_requests,
            completed_requests: stats.completed_requests,
            rejected_requests: stats.rejected_requests,
            timed_out_requests: stats.timed_out_requests,
            aborted_requests: stats.aborted_requests,
            request_bytes: stats.request_bytes,
            response_bytes: stats.response_bytes,
            active_requests: stats.active_requests,
            pending_requests: stats.pending_requests,
            pending_bytes: stats.pending_bytes,
            queued_requests: stats.queued_requests,
            peak_pending_requests: stats.peak_pending_requests,
            peak_pending_bytes: stats.peak_pending_bytes,
        }
    }
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-http-server-ffi",
    exports: [
        acacia_http_server_abi,
        acacia_http_server_register_pump_callback,
        acacia_http_server_register_route,
        acacia_http_server_clear_routes,
        acacia_http_server_start,
        acacia_http_server_begin_stop,
        acacia_http_server_report_fatal_error,
        acacia_http_server_stop,
        acacia_http_server_set_ready,
        acacia_http_server_status,
        acacia_http_server_bound_address,
        acacia_http_server_launch_address,
        acacia_http_server_stats,
        acacia_http_server_request_probe,
        acacia_http_server_request_copy,
        acacia_http_server_aborted_drain,
        acacia_http_server_complete,
    ],
}
