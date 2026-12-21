use acacia_ffi_abi::{ArgError, Out};
use acacia_render::CurrentRenderZones;
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::ffi::access::ffi_entity;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_ffi::ffi::zone_queries;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::ZoneDimension;

/// Acquire the active render output's frozen zone query handle and optional
/// selected anchor entity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_zones_get(
    out_has_zones: Out<'_, u8>,
    out_dimension: Out<'_, u8>,
    out_has_anchor: Out<'_, u8>,
    out_anchor: Out<'_, FfiEntity>,
    out_query: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_zones.is_null() {
            return report("out_has_zones", ArgError::Null { len: None });
        }
        if out_dimension.is_null() {
            return report("out_dimension", ArgError::Null { len: None });
        }
        if out_has_anchor.is_null() {
            return report("out_has_anchor", ArgError::Null { len: None });
        }
        if out_anchor.is_null() {
            return report("out_anchor", ArgError::Null { len: None });
        }
        if out_query.is_null() {
            return report("out_query", ArgError::Null { len: None });
        }

        write_world(|world| {
            let Some(zones) = CurrentRenderZones::current(world).map(|zones| zones.clone()) else {
                out_has_zones.write(0);
                out_dimension.write(0);
                out_has_anchor.write(0);
                out_anchor.write(FfiEntity(0));
                out_query.write(0);
                return StatusCode::Ok;
            };

            #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
            {
                let _ = zones;
                set_last_error("render zone dimension support is disabled");
                StatusCode::InternalError
            }

            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            {
                let (dimension, query_handle) = match zones.query.dimension() {
                    ZoneDimension::TwoD => {
                        #[cfg(feature = "dimension-2d")]
                        {
                            let Some(query) = acacia_zone::engine::zone_query_into_2d(zones.query) else {
                                set_last_error("missing 2D zone query");
                                return StatusCode::InternalError;
                            };
                            let Some(handle) = zone_queries::insert_render_zone_query_2d(world, query) else {
                                set_last_error("2D zone query handle table is full");
                                return StatusCode::PoolFull;
                            };
                            (1_u8, handle)
                        }
                        #[cfg(not(feature = "dimension-2d"))]
                        {
                            set_last_error("2D render zone support is disabled");
                            return StatusCode::InternalError;
                        }
                    }
                    ZoneDimension::ThreeD => {
                        #[cfg(feature = "dimension-3d")]
                        {
                            let Some(query) = acacia_zone::engine::zone_query_into_3d(zones.query) else {
                                set_last_error("missing 3D zone query");
                                return StatusCode::InternalError;
                            };
                            let Some(handle) = zone_queries::insert_render_zone_query_3d(world, query) else {
                                set_last_error("3D zone query handle table is full");
                                return StatusCode::PoolFull;
                            };
                            (2_u8, handle)
                        }
                        #[cfg(not(feature = "dimension-3d"))]
                        {
                            set_last_error("3D render zone support is disabled");
                            return StatusCode::InternalError;
                        }
                    }
                };
                out_has_zones.write(1);
                out_dimension.write(dimension);
                match zones.anchor {
                    Some(anchor) => {
                        out_has_anchor.write(1);
                        out_anchor.write(ffi_entity(anchor));
                    }
                    None => {
                        out_has_anchor.write(0);
                        out_anchor.write(FfiEntity(0));
                    }
                }
                out_query.write(query_handle);
                StatusCode::Ok
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg(test)]
#[path = "tests/render_zones.rs"]
mod tests;
