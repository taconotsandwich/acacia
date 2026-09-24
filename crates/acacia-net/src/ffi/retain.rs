/// Keep the managed P/Invoke surface in a statically linked host executable.
pub fn retain_managed_exports() {
    std::hint::black_box(super::acacia_net_authenticated_abi_v1 as *const () as usize);
    std::hint::black_box(super::acacia_net_authenticated_identity_v1 as *const () as usize);
    std::hint::black_box(super::acacia_net_broadcast_bytes as *const () as usize);
    std::hint::black_box(super::acacia_net_connections as *const () as usize);
    std::hint::black_box(super::acacia_net_disconnect as *const () as usize);
    std::hint::black_box(super::acacia_net_drain_events as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_disconnect_complete as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_disconnect_lease as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_message_type_id as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_outbound_complete as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_outbound_lease as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_outbound_next_len as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_peer_connected as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_peer_disconnected as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_push_inbound as *const () as usize);
    std::hint::black_box(super::acacia_net_ecs_ir_set_session as *const () as usize);
    std::hint::black_box(super::acacia_net_entity_find as *const () as usize);
    std::hint::black_box(super::acacia_net_entity_identity as *const () as usize);
    std::hint::black_box(super::acacia_net_entity_set_owner as *const () as usize);
    std::hint::black_box(super::acacia_net_inbox_drain as *const () as usize);
    std::hint::black_box(super::acacia_net_inbox_len as *const () as usize);
    std::hint::black_box(super::acacia_net_inbox_next_payload_len as *const () as usize);
    std::hint::black_box(super::acacia_net_interest_subscribe as *const () as usize);
    std::hint::black_box(super::acacia_net_interest_track as *const () as usize);
    std::hint::black_box(super::acacia_net_interest_untrack as *const () as usize);
    std::hint::black_box(super::acacia_net_interest_view as *const () as usize);
    std::hint::black_box(super::acacia_net_local_client_id as *const () as usize);
    #[cfg(any(feature = "quic", feature = "websocket"))]
    std::hint::black_box(super::acacia_net_managed_validator_revoke_v1 as *const () as usize);
    std::hint::black_box(super::acacia_net_message_type_id_from_path as *const () as usize);
    std::hint::black_box(super::acacia_net_peer_disconnect as *const () as usize);
    std::hint::black_box(super::acacia_net_peer_ready as *const () as usize);
    #[cfg(feature = "quic")]
    std::hint::black_box(
        super::acacia_net_quic_connect_custom_roots_authenticated_v1 as *const () as usize,
    );
    #[cfg(feature = "quic")]
    std::hint::black_box(
        super::acacia_net_quic_connect_pinned_certificate_authenticated_v1 as *const () as usize,
    );
    #[cfg(feature = "quic")]
    std::hint::black_box(
        super::acacia_net_quic_connect_webpki_authenticated_v1 as *const () as usize,
    );
    #[cfg(feature = "quic")]
    std::hint::black_box(
        super::acacia_net_quic_generate_local_development_identity as *const () as usize,
    );
    #[cfg(feature = "quic")]
    std::hint::black_box(super::acacia_net_quic_host_authenticated_v1 as *const () as usize);
    #[cfg(feature = "quic")]
    std::hint::black_box(super::acacia_net_quic_listen_authenticated_v1 as *const () as usize);
    std::hint::black_box(super::acacia_net_register_recv as *const () as usize);
    std::hint::black_box(super::acacia_net_register_send as *const () as usize);
    std::hint::black_box(super::acacia_net_rpc_send as *const () as usize);
    std::hint::black_box(super::acacia_net_script_rpc_send as *const () as usize);
    std::hint::black_box(super::acacia_net_acknowledge_input as *const () as usize);
    std::hint::black_box(super::acacia_net_input_ack as *const () as usize);
    std::hint::black_box(super::acacia_net_send_bytes as *const () as usize);
    #[cfg(any(feature = "quic", feature = "websocket"))]
    std::hint::black_box(super::acacia_net_server_start as *const () as usize);
    std::hint::black_box(super::acacia_net_session_stats as *const () as usize);
    std::hint::black_box(super::acacia_net_session_status as *const () as usize);
    std::hint::black_box(super::acacia_net_standalone_create as *const () as usize);
    #[cfg(feature = "quic")]
    std::hint::black_box(
        super::acacia_net_standalone_create_quic_server_authenticated_v1 as *const () as usize,
    );
    std::hint::black_box(super::acacia_net_standalone_destroy as *const () as usize);
    std::hint::black_box(super::acacia_net_standalone_tick as *const () as usize);
    std::hint::black_box(super::acacia_net_stop as *const () as usize);
    std::hint::black_box(super::acacia_net_time as *const () as usize);
}
