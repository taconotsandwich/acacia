using System.Reflection;
using System.Runtime.InteropServices;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class NetworkAbiTests
{
    private static readonly string[] WorldBackedImports =
    [
        "acacia_net_script_rpc_send",
        "acacia_net_entity_identity",
        "acacia_net_peer_ready",
        "acacia_net_peer_disconnect",
        "acacia_net_time",
        "acacia_net_acknowledge_input",
        "acacia_net_input_ack",
        "acacia_net_entity_find",
        "acacia_net_entity_set_owner",
        "acacia_net_interest_view",
        "acacia_net_interest_track",
        "acacia_net_interest_untrack",
        "acacia_net_interest_subscribe",
        "acacia_net_session_status",
        "acacia_net_session_stats",
        "acacia_net_ecs_ir_message_type_id",
        "acacia_net_ecs_ir_set_session",
        "acacia_net_ecs_ir_peer_connected",
        "acacia_net_ecs_ir_peer_disconnected",
        "acacia_net_ecs_ir_disconnect_lease",
        "acacia_net_ecs_ir_disconnect_complete",
        "acacia_net_ecs_ir_push_inbound",
        "acacia_net_ecs_ir_outbound_next_len",
        "acacia_net_ecs_ir_outbound_lease",
        "acacia_net_ecs_ir_outbound_complete",
        "acacia_net_get_last_error",
        "acacia_net_clear_error",
    ];

    [Fact]
    public void ScriptRpcRequestAbi_PreservesTheNativeRecordLayout()
    {
        Assert.Equal(48, Marshal.SizeOf<FfiScriptRpcRequest>());
        Assert.Equal((IntPtr)32, Marshal.OffsetOf<FfiScriptRpcRequest>(nameof(FfiScriptRpcRequest.Recipient)));
        Assert.Equal((IntPtr)40, Marshal.OffsetOf<FfiScriptRpcRequest>(nameof(FfiScriptRpcRequest.Target)));
    }

    [Fact]
    public void EntityIdentityAbi_PreservesUnsignedValuesAndExportsWorldOperations()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiNetworkIdentity>());
        Assert.Equal((IntPtr)8, Marshal.OffsetOf<FfiNetworkIdentity>(nameof(FfiNetworkIdentity.Owner)));
        var identity = new NetworkIdentity(ulong.MaxValue, new ClientId(1UL << 63));
        Assert.Equal(ulong.MaxValue, identity.NetworkId);
        Assert.Equal(1UL << 63, identity.Owner.Raw);
        IntPtr handle = NativeLibrary.Load(Path.Combine(AppContext.BaseDirectory, NetworkLibraryFileName()));
        try
        {
            Assert.True(NativeLibrary.TryGetExport(handle, "acacia_net_entity_identity", out _));
            Assert.True(NativeLibrary.TryGetExport(handle, "acacia_net_entity_set_owner", out _));
            Assert.True(NativeLibrary.TryGetExport(handle, "acacia_net_peer_disconnect", out _));
        }
        finally { NativeLibrary.Free(handle); }
    }

    [Fact]
    public void NetworkTimeAbi_PreservesClockPrecision()
    {
        Assert.Equal(48, Marshal.SizeOf<FfiNetworkTime>());
        Assert.Equal((IntPtr)40, Marshal.OffsetOf<FfiNetworkTime>(nameof(FfiNetworkTime.Valid)));
        var time = new NetworkTime(ulong.MaxValue, 2.0, 1.0 / 60.0, 0.1, 0.02);
        Assert.Equal(ulong.MaxValue, time.ServerTick);
        Assert.Equal(2.07, time.EstimatedServerElapsed, precision: 9);
        IntPtr handle = NativeLibrary.Load(Path.Combine(AppContext.BaseDirectory, NetworkLibraryFileName()));
        try { Assert.True(NativeLibrary.TryGetExport(handle, "acacia_net_time", out _)); }
        finally { NativeLibrary.Free(handle); }
    }

    [Fact]
    public void StandaloneQuicServerAbi_ReturnsHandleAndLeaseInOneStruct()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiStandaloneQuicServer>());
        Assert.Equal((IntPtr)8, Marshal.OffsetOf<FfiStandaloneQuicServer>(nameof(FfiStandaloneQuicServer.ValidatorLease)));
    }

    [Fact]
    public void NetworkInputAckAbi_BindsFullWidthSnapshotsToInputSequences()
    {
        Assert.Equal(32, Marshal.SizeOf<FfiNetworkInputAck>());
        Assert.Equal((IntPtr)24, Marshal.OffsetOf<FfiNetworkInputAck>(nameof(FfiNetworkInputAck.Valid)));
        var ack = new NetworkInputAck(ulong.MaxValue, uint.MaxValue, 1UL << 63);
        Assert.Equal(ulong.MaxValue, ack.SnapshotSequence);
        Assert.Equal(uint.MaxValue, ack.Sequence);
        Assert.Equal(1UL << 63, ack.ServerTick);
        IntPtr handle = NativeLibrary.Load(Path.Combine(AppContext.BaseDirectory, NetworkLibraryFileName()));
        try
        {
            Assert.True(NativeLibrary.TryGetExport(handle, "acacia_net_acknowledge_input", out _));
            Assert.True(NativeLibrary.TryGetExport(handle, "acacia_net_input_ack", out _));
        }
        finally { NativeLibrary.Free(handle); }
    }

    private static readonly string[] RemovedEntryPoints =
    [
        "acacia_net_listen",
        "acacia_net_connect",
        "acacia_net_quic_listen_with_identity",
        "acacia_net_quic_host_with_identity",
        "acacia_net_quic_connect_webpki",
        "acacia_net_quic_connect_custom_roots",
        "acacia_net_quic_connect_pinned_certificate",
        "acacia_net_standalone_create_quic_server",
    ];

    [Fact]
    public void AuthenticatedNetworkAbi_IsVersionedAndHasNoOldEntryPoints()
    {
        string path = Path.Combine(AppContext.BaseDirectory, NetworkLibraryFileName());
        Assert.True(File.Exists(path), $"Native network library was not staged at {path}.");
        IntPtr handle = NativeLibrary.Load(path);
        try
        {
            NativeLibraryResolver.ValidateAuthenticatedNetAbi(handle);
            foreach (string export in RemovedEntryPoints)
                Assert.False(NativeLibrary.TryGetExport(handle, export, out _), export);
        }
        finally
        {
            NativeLibrary.Free(handle);
        }
    }

    [Fact]
    public void AuthenticatedNetworkAbi_RejectsAnUnmarkedNativeLibrary()
    {
        IntPtr handle = NativeLibrary.Load(SystemLibraryName());
        try
        {
            Assert.Throws<BadImageFormatException>(() =>
                NativeLibraryResolver.ValidateAuthenticatedNetAbi(handle));
        }
        finally
        {
            NativeLibrary.Free(handle);
        }
    }

    [Fact]
    public void HttpAbi_IsVersionedAndRejectsUnmarkedLibraries()
    {
        string path = Path.Combine(AppContext.BaseDirectory, HttpLibraryFileName());
        Assert.True(File.Exists(path), $"Native HTTP library was not staged at {path}.");
        IntPtr handle = NativeLibrary.Load(path);
        try
        {
            NativeLibraryResolver.ValidateHttpAbi(handle);
        }
        finally
        {
            NativeLibrary.Free(handle);
        }

        handle = NativeLibrary.Load(SystemLibraryName());
        try
        {
            Assert.Throws<BadImageFormatException>(() => NativeLibraryResolver.ValidateHttpAbi(handle));
        }
        finally
        {
            NativeLibrary.Free(handle);
        }
    }

    [Fact]
    public void ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated()
    {
        Dictionary<string, LibraryImportAttribute> imports = typeof(NativeMethods)
            .GetMethods(BindingFlags.NonPublic | BindingFlags.Static)
            .Where(method => method.Name.StartsWith("acacia_net_", StringComparison.Ordinal))
            .Select(method => (Method: method, Import: method.GetCustomAttribute<LibraryImportAttribute>()))
            .Where(entry => entry.Import is not null)
            .ToDictionary(
                entry => entry.Method.Name,
                entry => entry.Import!,
                StringComparer.Ordinal);

#if ACACIA_BROWSER
        const string expectedWorldLibrary = "acacia_web_bridge";
#else
        const string expectedWorldLibrary = "acacia_net";
#endif
        foreach (string method in WorldBackedImports)
        {
            Assert.True(
                imports.Remove(method, out LibraryImportAttribute? import),
                $"Missing network import {method}.");
            Assert.Equal(expectedWorldLibrary, import.LibraryName);
            if (method == "acacia_net_get_last_error")
                Assert.Equal("acacia_get_last_error", import.EntryPoint);
            if (method == "acacia_net_clear_error")
                Assert.Equal("acacia_clear_error", import.EntryPoint);
        }

        Assert.NotEmpty(imports);
        Assert.All(imports, entry => Assert.Equal("acacia_net", entry.Value.LibraryName));

        (Type Type, string Namespace)[] movedTypes =
        {
            (typeof(ChannelKind), "Acacia.Engine.Networking"),
            (typeof(SendTarget), "Acacia.Engine.Networking"),
            (typeof(NetworkTransportKind), "Acacia.Engine.Networking"),
            (typeof(NetworkEndpoint), "Acacia.Engine.Networking"),
            (typeof(NetworkClientOptions), "Acacia.Engine.Networking"),
            (typeof(NetworkServerOptions), "Acacia.Engine.Networking"),
            (typeof(DisconnectReason), "Acacia.Engine.Networking"),
            (typeof(NetError), "Acacia.Engine.Networking"),
            (typeof(ClientId), "Acacia.Engine.Networking"),
            (typeof(INetMessage), "Acacia.Engine.Networking"),
            (typeof(Network), "Acacia.Engine.Networking"),
            (typeof(NetworkIdentity), "Acacia.Engine.Networking"),
            (typeof(PostcardWriter), "Acacia.Engine.Networking"),
            (typeof(PostcardReader), "Acacia.Engine.Networking"),
            (typeof(NetSession), "Acacia.Engine.Networking"),
            (typeof(NetException), "Acacia.Engine.Networking"),
            (typeof(NetTypeRegistry), "Acacia.Engine.Networking"),
            (typeof(NetTypeRegistry.EncodeDelegate<>), "Acacia.Engine.Networking"),
            (typeof(NetTypeRegistry.DecodeDelegate<>), "Acacia.Engine.Networking"),
            (typeof(NetworkCredentialTransportPolicy), "Acacia.Engine.Networking"),
            (typeof(NetworkCredentials), "Acacia.Engine.Networking"),
            (typeof(JoinTicketSigningKey), "Acacia.Engine.Networking"),
            (typeof(JoinTicketValidationOptions), "Acacia.Engine.Networking"),
            (typeof(JoinTicketIssuer), "Acacia.Engine.Networking"),
            (typeof(IssuedJoinTicket), "Acacia.Engine.Networking"),
            (typeof(JoinTicketIdentity), "Acacia.Engine.Networking"),
            (typeof(JoinTicketAuthenticator), "Acacia.Engine.Networking"),
            (typeof(NetworkServerIdentity), "Acacia.Engine.Networking"),
            (typeof(QuicClientTrust), "Acacia.Engine.Networking"),
            (typeof(QuicLocalDevelopmentIdentity), "Acacia.Engine.Networking"),
        };
        var engineAssembly = typeof(AcaciaScript).Assembly;

        foreach ((Type type, string expectedNamespace) in movedTypes)
        {
            Assert.Equal(expectedNamespace, type.Namespace);
            Assert.Null(engineAssembly.GetType($"Acacia.Engine.{type.Name}", throwOnError: false));
        }
    }

    private static string NetworkLibraryFileName()
    {
        if (OperatingSystem.IsWindows())
            return "acacia_net.dll";
        if (OperatingSystem.IsMacOS())
            return "libacacia_net.dylib";
        return "libacacia_net.so";
    }

    private static string HttpLibraryFileName()
    {
        if (OperatingSystem.IsWindows())
            return "acacia_http.dll";
        if (OperatingSystem.IsMacOS())
            return "libacacia_http.dylib";
        return "libacacia_http.so";
    }

    private static string SystemLibraryName()
    {
        if (OperatingSystem.IsWindows())
            return "kernel32.dll";
        if (OperatingSystem.IsMacOS())
            return "/usr/lib/libSystem.B.dylib";
        return "libc.so.6";
    }
}
