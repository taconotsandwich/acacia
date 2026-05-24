// Hand-written P/Invoke declarations for the `acacia-net` C ABI (W4b).
// Authoritative reference: crates/acacia-net/FFI_CONTRACT.md.
// `[DllImport]` (not `[LibraryImport]`) to match the existing engine
// surface.
//
// W7: the net symbols live in their own cdylib (`libacacia_net.so` /
// `acacia_net.dll` / `libacacia_net.dylib`), produced by the
// `acacia-net` crate when the `ffi` Cargo feature is enabled (see
// `crates/acacia-net/Cargo.toml` `[lib] crate-type = ["rlib", "cdylib"]`).
// Splitting the net library out of the main `acacia_ffi` runtime makes
// the FFI loadable from `dotnet test` hosts and from any process that
// is not the runtime binary -- the same convention C# `[DllImport]`
// names use for every other native dep. The resolver in
// `NativeLibraryResolver.cs` falls back to the main-program handle
// when the cdylib is not on the search path.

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
/// Rust `FfiNetEvent` record (40 bytes, 8-byte aligned).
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
}

internal static partial class NativeMethods
{
    // Network-FFI cdylib name. Produced by `cargo build --package acacia-net
    // --features ffi` as `libacacia_net.so` (Unix) / `acacia_net.dll`
    // (Windows) / `libacacia_net.dylib` (macOS). Separate from
    // `BindgenLibName = "acacia_ffi"` (the runtime aggregate) because the
    // network ABI ships in its own cdylib so dotnet-test hosts can load
    // it without dragging in the full runtime. See
    // `NativeLibraryResolver.cs` for the resolver fallback.
    private const string NetLibName = "acacia_net";

    // -----------------------------------------------------------------------
    // MessageTypeId
    // -----------------------------------------------------------------------

    /// <summary>
    /// Compute the network <c>MessageTypeId</c> for a UTF-8 type path.
    /// </summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_message_type_id_from_path(
        IntPtr path_ptr,
        int path_len,
        IntPtr out_id);

    // -----------------------------------------------------------------------
    // Connection control
    // -----------------------------------------------------------------------

    /// <summary>Start listening on a UTF-8 socket address.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_listen(IntPtr addr_ptr, int addr_len);

    /// <summary>Initiate an outbound connection to a UTF-8 socket address.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_connect(IntPtr addr_ptr, int addr_len, IntPtr out_conn);

    /// <summary>Close a connection.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_disconnect(ulong conn);

    /// <summary>
    /// Snapshot the currently-known connection list. With a null or too-small
    /// buffer, writes the required count and returns Ok without copying.
    /// </summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_connections(IntPtr buf, int buf_capacity, IntPtr out_count);

    // -----------------------------------------------------------------------
    // Registration and raw-bytes send/recv
    // -----------------------------------------------------------------------

    /// <summary>Declare that the local app sends messages with the given id on the given channel.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_register_send(ulong type_id, byte channel);

    /// <summary>Declare that the local app receives messages with the given id on the given channel.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_register_recv(ulong type_id, byte channel);

    /// <summary>Send a pre-encoded payload to a single connection.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_send_bytes(
        ulong conn,
        ulong type_id,
        byte channel,
        IntPtr bytes_ptr,
        int bytes_len);

    /// <summary>Broadcast a pre-encoded payload to all connected peers.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_broadcast_bytes(
        ulong type_id,
        byte channel,
        IntPtr bytes_ptr,
        int bytes_len);

    /// <summary>Drain pending inbound messages for a given type id.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_inbox_drain(
        ulong type_id,
        IntPtr out_records,
        int capacity,
        IntPtr payload_buf,
        int payload_capacity,
        IntPtr out_count,
        IntPtr out_payload_used);

    /// <summary>Probe the pending message count for a given type id.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_inbox_len(ulong type_id, IntPtr out_len);

    // -----------------------------------------------------------------------
    // Lifecycle event polling
    // -----------------------------------------------------------------------

    /// <summary>Drain pending <c>NetEvent</c>s into a caller-provided buffer.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_drain_events(
        IntPtr out_events,
        int capacity,
        IntPtr out_count);

    // -----------------------------------------------------------------------
    // Stubs (W4c source-generator wiring; currently return NotImplemented)
    // -----------------------------------------------------------------------

    /// <summary>Route an RPC payload through the typed target table. Stub today.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_rpc_send(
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
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_standalone_create(
        byte mode,
        IntPtr addr_ptr,
        int addr_len,
        IntPtr out_handle);

    /// <summary>Drive one schedule tick on a standalone session.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_standalone_tick(ulong handle);

    /// <summary>Tear down a standalone session and clear the thread-local world pointer.</summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_standalone_destroy(ulong handle);

    /// <summary>
    /// W8.5 fix A8: read the local connection id assigned by the runtime,
    /// or 0 if the local side has not yet accepted/initiated a connection.
    /// Used by <c>NetworkIdentity.IsOwner</c> on clients.
    /// </summary>
    [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint acacia_net_local_client_id(IntPtr out_conn);
}
