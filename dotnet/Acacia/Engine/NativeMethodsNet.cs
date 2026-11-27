// Hand-written native declarations for the `acacia-net` C ABI (W4b).
// Authoritative reference: crates/acacia-net/src/ffi.rs.
//
// W7: the net symbols live in their own cdylib (`libacacia_net.so` /
// `acacia_net.dll` / `libacacia_net.dylib`), produced by the
// `acacia-net` crate when the `ffi` Cargo feature is enabled (see
// `crates/acacia-net/Cargo.toml` `[lib] crate-type = ["rlib", "cdylib"]`).
// Splitting the net library out of the main `acacia_ffi` runtime makes
// the FFI loadable from `dotnet test` hosts and from any process that
// is not the runtime binary -- the same named-native-library convention used
// for every other native dep. Production runtime hosts can also
// resolve these symbols from the main-program handle through
// `NativeLibraryResolver.cs`.

using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

// ---------------------------------------------------------------------------
// FFI-safe value types used by the network ABI.
// ---------------------------------------------------------------------------

/// <summary>
/// Raw inbound message slot drained from a per-type inbox. Mirrors the Rust
/// `FfiRawIncoming` record (24 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiRawIncoming
{
    public ulong From;
    public byte Channel;
    public byte Pad0;
    public byte Pad1;
    public byte Pad2;
    public uint PayloadOffset;
    public uint PayloadLen;
    public uint Reserved;
}

/// <summary>
/// Network lifecycle event slot drained by the per-tick pump. Mirrors the
/// Rust `FfiNetEvent` record (288 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FfiNetEvent
{
    public byte Kind;
    public byte HasConn;
    public byte DisconnectReason;
    public byte Pad0;
    public ulong Conn;
    public fixed byte AddrV6[16];
    public ushort AddrPort;
    public fixed byte Pad1[6];
    public ushort DetailLen;
    public byte DetailTruncated;
    public fixed byte Pad2[5];
    public fixed byte Detail[240];
}

/// <summary>
/// Atomic native lifecycle snapshot. Mirrors Rust `FfiSessionStatus`
/// (32 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FfiSessionStatus
{
    public byte Role;
    public byte State;
    public fixed byte Pad0[6];
    public ulong Generation;
    public ulong EngineEventsDropped;
    public ulong FfiEventsDropped;
}

/// <summary>
/// Atomic native runtime-counter snapshot. Mirrors Rust <c>FfiNetStats</c>
/// (224 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiNetStats
{
    public ulong ConnectCommands;
    public ulong CancelConnectCommands;
    public ulong DisconnectCommands;
    public ulong SendCommands;
    public ulong BroadcastCommands;
    public ulong CommandBackpressure;
    public ulong CommandByteBackpressure;
    public ulong CommandDisconnected;
    public ulong TransportErrors;
    public ulong ConnectionsOpened;
    public ulong ConnectionsClosed;
    public ulong FramesSent;
    public ulong BytesSent;
    public ulong TransportPayloadsReceived;
    public ulong BytesReceived;
    public ulong FramesReceived;
    public ulong FrameDecodeErrors;
    public ulong PartialFrames;
    public ulong UnknownMessageIds;
    public ulong RawMessagesRouted;
    public ulong RawInboxMessagesDropped;
    public ulong RawInboxBytesDropped;
    public ulong TypedMessagesRouted;
    public ulong TypedInboxMessagesDropped;
    public ulong TypedInboxBytesDropped;
    public ulong TypedDecodeErrors;
    public ulong TapMessagesDropped;
    public ulong TapBytesDropped;
}

/// <summary>
/// Atomic authenticated ACJT principal snapshot (2088 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FfiAuthenticatedIdentity
{
    public fixed byte Subject[16];
    public ulong IssuedAt;
    public ulong ExpiresAt;
    public ushort ClaimsLen;
    public fixed byte Pad[6];
    public fixed byte Claims[2048];
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiByteSlice
{
    public IntPtr Ptr;
    public int Len;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiReplicationBridgeLease
{
    public ulong LeaseId;
    public ulong Peer;
    public int PayloadLen;
    public uint Reserved;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiReplicationBridgeDisconnectLease
{
    public ulong RequestId;
    public ulong Peer;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiNetworkIdentity
{
    public ulong NetworkId;
    public ulong Owner;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiStandaloneQuicServer
{
    public ulong Handle;
    public ulong ValidatorLease;
}

internal static partial class NativeMethods
{
    // Network-FFI cdylib name. Produced by `cargo build --package
    // acacia-net-cdylib --features acacia-net/script-bridge` as `libacacia_net.so`
    // (Unix) / `acacia_net.dll` (Windows) / `libacacia_net.dylib` (macOS). Separate from
    // `BindgenLibName = "acacia_ffi"` (the runtime aggregate) because the
    // network ABI ships in its own cdylib so dotnet-test hosts can load
    // it without dragging in the full runtime. Production runtime hosts can
    // still resolve the same symbols from the main-program handle.
    private const string NetLibName = "acacia_net";
#if ACACIA_BROWSER
    private const string WorldNetLibName = "acacia_web_bridge";
#else
    private const string WorldNetLibName = NetLibName;
#endif

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_entity_identity(Entity entity, IntPtr out_identity);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_entity_set_owner(Entity entity, ulong owner);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_net_peer_ready(ulong peer);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_peer_disconnect(ulong peer);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_time(ulong peer, IntPtr out_time);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_acknowledge_input();

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_input_ack(Entity entity, ulong script_type, ulong attachment, IntPtr out_ack);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_entity_find(ulong id, out Entity entity);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_script_rpc_send(
        IntPtr request, IntPtr payload, int length);

    // -----------------------------------------------------------------------
    // MessageTypeId
    // -----------------------------------------------------------------------

    /// <summary>
    /// Compute the network <c>MessageTypeId</c> for a UTF-8 type path.
    /// </summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_message_type_id_from_path(
        IntPtr path_ptr,
        int path_len,
        IntPtr out_id);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_net_ecs_ir_message_type_id();

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_set_session(byte role);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_peer_connected(ulong peer, ulong localClient);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_peer_disconnected(ulong peer);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_disconnect_lease(IntPtr out_lease);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_disconnect_complete(
        ulong request_id,
        byte accepted);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_push_inbound(
        ulong peer,
        IntPtr payload_ptr,
        int payload_len);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_outbound_next_len(IntPtr out_len);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_outbound_lease(
        IntPtr out_lease,
        IntPtr payload_ptr,
        int payload_capacity);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_ecs_ir_outbound_complete(
        ulong lease_id,
        byte accepted);

    // -----------------------------------------------------------------------
    // Connection control
    // -----------------------------------------------------------------------

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_stop();

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_session_status(IntPtr out_status);

    [LibraryImport(WorldNetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_session_stats(IntPtr out_stats);

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_quic_connect_webpki_authenticated_v1(
        IntPtr addr_ptr,
        int addr_len,
        IntPtr server_name_ptr,
        int server_name_len,
        IntPtr credentials_ptr,
        int credentials_len,
        IntPtr out_conn);

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_quic_connect_custom_roots_authenticated_v1(
        IntPtr addr_ptr,
        int addr_len,
        IntPtr server_name_ptr,
        int server_name_len,
        IntPtr roots,
        int root_count,
        IntPtr credentials_ptr,
        int credentials_len,
        IntPtr out_conn);

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_quic_connect_pinned_certificate_authenticated_v1(
        IntPtr addr_ptr,
        int addr_len,
        IntPtr server_name_ptr,
        int server_name_len,
        IntPtr certificate_ptr,
        int certificate_len,
        IntPtr credentials_ptr,
        int credentials_len,
        IntPtr out_conn);

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_quic_generate_local_development_identity(
        IntPtr server_name_ptr,
        int server_name_len,
        IntPtr certificate_out,
        int certificate_capacity,
        IntPtr out_certificate_len,
        IntPtr private_key_out,
        int private_key_capacity,
        IntPtr out_private_key_len);

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_managed_validator_revoke_v1(ulong validator_lease);

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_authenticated_identity_v1(
        ulong conn,
        IntPtr out_identity);

    /// <summary>Close a connection.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_disconnect(ulong conn);

    /// <summary>
    /// Snapshot the currently-known connection list. With a null or too-small
    /// buffer, writes the required count and returns Ok without copying.
    /// </summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_connections(IntPtr buf, int buf_capacity, IntPtr out_count);

    // -----------------------------------------------------------------------
    // Registration and raw-bytes send/recv
    // -----------------------------------------------------------------------

    /// <summary>Declare that the local app sends messages with the given id on the given channel.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_register_send(ulong type_id, byte channel);

    /// <summary>Declare that the local app receives messages with the given id on the given channel.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_register_recv(ulong type_id, byte channel);

    /// <summary>Send a pre-encoded payload to a single connection.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_send_bytes(
        ulong conn,
        ulong type_id,
        byte channel,
        IntPtr bytes_ptr,
        int bytes_len);

    /// <summary>Broadcast a pre-encoded payload to all connected peers.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_broadcast_bytes(
        ulong type_id,
        byte channel,
        IntPtr bytes_ptr,
        int bytes_len);

    /// <summary>Drain pending inbound messages for a given type id.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_inbox_drain(
        ulong type_id,
        IntPtr out_records,
        int capacity,
        IntPtr payload_buf,
        int payload_capacity,
        IntPtr out_count,
        IntPtr out_payload_used);

    /// <summary>Probe the pending message count for a given type id.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_inbox_len(ulong type_id, IntPtr out_len);

    /// <summary>Probe the byte length of the next pending message for a given type id.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_inbox_next_payload_len(ulong type_id, IntPtr out_len);

    // -----------------------------------------------------------------------
    // Lifecycle event polling
    // -----------------------------------------------------------------------

    /// <summary>Drain pending <c>NetEvent</c>s into a caller-provided buffer.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_drain_events(
        IntPtr out_events,
        int capacity,
        IntPtr out_count);

    // -----------------------------------------------------------------------
    // RPC send
    // -----------------------------------------------------------------------

    /// <summary>Route an encoded RPC payload to a single peer or all peers.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_rpc_send(
        ulong type_id,
        byte target_kind,
        ulong target_conn,
        IntPtr bytes_ptr,
        int bytes_len);

    // -----------------------------------------------------------------------
    // W8.5 fix A2: standalone bootstrap (samples / harnesses / integration tests).
    // -----------------------------------------------------------------------

    /// <summary>
    /// Bootstrap a minimal `App` + `World` with `NetPlugin` installed, set
    /// the thread-local world pointer, and return an opaque handle. Pairs
    /// with <see cref="acacia_net_standalone_tick"/> and
    /// <see cref="acacia_net_standalone_destroy"/>.
    /// </summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_standalone_create(IntPtr out_handle);

    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_standalone_create_quic_server_authenticated_v1(
        IntPtr addr_ptr,
        int addr_len,
        IntPtr certificates,
        int certificate_count,
        IntPtr private_key_ptr,
        int private_key_len,
        IntPtr validator,
        IntPtr validator_context,
        IntPtr out_server);

    /// <summary>Drive one schedule tick on a standalone session.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_standalone_tick(ulong handle);

    /// <summary>Tear down a standalone session and clear the thread-local world pointer.</summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_standalone_destroy(ref ulong handle);

    /// <summary>
    /// W8.5 fix A8: read the local connection id assigned by the runtime,
    /// or 0 if the local side has not yet accepted/initiated a connection.
    /// Used by <c>NetworkIdentity.IsOwner</c> on clients.
    /// </summary>
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_net_local_client_id(IntPtr out_conn);

    [LibraryImport(WorldNetLibName, EntryPoint = "acacia_get_last_error")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_net_get_last_error(IntPtr output, int capacity);

    [LibraryImport(WorldNetLibName, EntryPoint = "acacia_clear_error")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_net_clear_error();
}
