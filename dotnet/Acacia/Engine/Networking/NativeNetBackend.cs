using System.Net;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using Acacia.Engine.Serialization;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Networking;

internal sealed partial class NativeNetBackend : INetBackend
{
    private readonly INativeNetBackendLifecycle _lifecycle;
    private bool _active;
    private RuntimeGCHandle _authenticatorHandle;
    private ulong _validatorLease;

    internal NativeNetBackend()
        : this(NativeNetBackendLifecycle.Instance) { }

    internal NativeNetBackend(INativeNetBackendLifecycle lifecycle)
    {
        _lifecycle = lifecycle ?? throw new ArgumentNullException(nameof(lifecycle));
    }

    public NetworkTransportKind Kind { get; internal set; } = NetworkTransportKind.Quic;
    public ulong DroppedEventCount => 0;

    public void Tick() { }

    public void Listen(NetworkServerOptions options)
    {
        StartAuthority(options, hostMode: false);
        _active = true;
    }

    internal void Host(NetworkServerOptions options)
    {
        StartAuthority(options, hostMode: true);
        _active = true;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte ValidateJoinTicket(IntPtr context, IntPtr ticketPtr, int ticketLength)
    {
        try
        {
            if (
                context == IntPtr.Zero
                || ticketPtr == IntPtr.Zero
                || ticketLength is < JoinTicketWire.MinimumTicketBytes or > JoinTicketWire.MaxTicketBytes
            )
            {
                return 0;
            }
            RuntimeGCHandle handle = RuntimeGCHandle.FromIntPtr(context);
            if (handle.Target is not JoinTicketAuthenticator authenticator)
                return 0;
            unsafe
            {
                return authenticator.TryValidate(new ReadOnlySpan<byte>((void*)ticketPtr, ticketLength), out _)
                    ? (byte)1
                    : (byte)0;
            }
        }
        catch
        {
            return 0;
        }
    }

    public ConnectionId Connect(NetworkClientOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Endpoint.Transport != NetworkTransportKind.Quic)
            throw new ArgumentException("Native QUIC backend requires a QUIC endpoint.", nameof(options));
        QuicClientTrust trust = options.QuicTrust
            ?? throw new ArgumentException("QUIC client trust and TLS server name are required.", nameof(options));
        ArgumentNullException.ThrowIfNull(options.Credentials);
        byte[] serverName = RuntimeReferenceGuards.GetUtf8Bytes(trust.ServerName, nameof(options));
        IReadOnlyList<IPEndPoint> candidates = QuicEndpointResolver.Resolve(options.Endpoint);
        // Native connect returns after scheduling the handshake, not after it
        // succeeds. Select the resolver's first candidate honestly; a loop here
        // would look like failover while every later candidate is unreachable
        // after the first asynchronous dial is accepted.
        byte[] address = RuntimeReferenceGuards.GetUtf8Bytes(candidates[0].ToString(), nameof(options));
        byte[] credentialSnapshot = options.Credentials.CreateSnapshot();
        try
        {
            unsafe
            {
                ulong outConn = 0;
                fixed (byte* addressPtr = address)
                fixed (byte* serverNamePtr = serverName)
                fixed (byte* credentialsPtr = credentialSnapshot)
                {
                    uint status = trust.Kind switch
                    {
                        QuicTrustKind.WebPki => NativeMethods.acacia_net_quic_connect_webpki_authenticated(
                            (IntPtr)addressPtr,
                            address.Length,
                            (IntPtr)serverNamePtr,
                            serverName.Length,
                            (IntPtr)credentialsPtr,
                            credentialSnapshot.Length,
                            (IntPtr)(&outConn)
                        ),
                        QuicTrustKind.CustomRoots => ConnectWithCertificateSlices(
                            addressPtr,
                            address.Length,
                            serverNamePtr,
                            serverName.Length,
                            trust.Certificates,
                            credentialsPtr,
                            credentialSnapshot.Length,
                            &outConn
                        ),
                        QuicTrustKind.PinnedCertificate => ConnectWithPinnedCertificate(
                            addressPtr,
                            address.Length,
                            serverNamePtr,
                            serverName.Length,
                            trust.Certificates[0],
                            credentialsPtr,
                            credentialSnapshot.Length,
                            &outConn
                        ),
                        _ => throw new InvalidOperationException("Unknown QUIC trust policy."),
                    };
                    NetStatus.ThrowIfError(status, $"acacia_net_quic_connect_{trust.Kind}");
                }
                _active = true;
                return new ConnectionId(outConn);
            }
        }
        finally
        {
            CryptographicOperations.ZeroMemory(credentialSnapshot);
        }
    }

    private static unsafe uint ConnectWithCertificateSlices(
        byte* addressPtr,
        int addressLength,
        byte* serverNamePtr,
        int serverNameLength,
        IReadOnlyList<byte[]> certificates,
        byte* credentialsPtr,
        int credentialsLength,
        ulong* outConn
    )
    {
        var handles = new RuntimeGCHandle[certificates.Count];
        var slices = new FfiByteSlice[certificates.Count];
        try
        {
            for (int i = 0; i < certificates.Count; i++)
            {
                handles[i] = RuntimeGCHandle.Alloc(certificates[i], GCHandleType.Pinned);
                slices[i] = new FfiByteSlice { Ptr = handles[i].AddrOfPinnedObject(), Len = certificates[i].Length };
            }
            fixed (FfiByteSlice* rootsPtr = slices)
            {
                return NativeMethods.acacia_net_quic_connect_custom_roots_authenticated(
                    (IntPtr)addressPtr,
                    addressLength,
                    (IntPtr)serverNamePtr,
                    serverNameLength,
                    (IntPtr)rootsPtr,
                    slices.Length,
                    (IntPtr)credentialsPtr,
                    credentialsLength,
                    (IntPtr)outConn
                );
            }
        }
        finally
        {
            foreach (RuntimeGCHandle handle in handles)
            {
                if (handle.IsAllocated)
                    handle.Free();
            }
        }
    }

    private static unsafe uint ConnectWithPinnedCertificate(
        byte* addressPtr,
        int addressLength,
        byte* serverNamePtr,
        int serverNameLength,
        byte[] certificate,
        byte* credentialsPtr,
        int credentialsLength,
        ulong* outConn
    )
    {
        fixed (byte* certificatePtr = certificate)
        {
            return NativeMethods.acacia_net_quic_connect_pinned_certificate_authenticated(
                (IntPtr)addressPtr,
                addressLength,
                (IntPtr)serverNamePtr,
                serverNameLength,
                (IntPtr)certificatePtr,
                certificate.Length,
                (IntPtr)credentialsPtr,
                credentialsLength,
                (IntPtr)outConn
            );
        }
    }

    public void Disconnect(ConnectionId conn)
    {
        uint status = NativeMethods.acacia_net_disconnect(conn.Raw);
        NetStatus.ThrowIfError(status, "acacia_net_disconnect");
    }

    public IReadOnlyCollection<ConnectionId> ConnectionsSnapshot()
    {
        int count = 0;
        unsafe
        {
            uint probe = NativeMethods.acacia_net_connections(IntPtr.Zero, 0, (IntPtr)(&count));
            if (probe != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return Array.Empty<ConnectionId>();
            }
        }
        if (count <= 0)
            return Array.Empty<ConnectionId>();

        for (int attempt = 0; attempt < 4; attempt++)
        {
            ulong[] raw = new ulong[count];
            int wrote = 0;
            unsafe
            {
                fixed (ulong* p = raw)
                {
                    uint status = NativeMethods.acacia_net_connections((IntPtr)p, raw.Length, (IntPtr)(&wrote));
                    if (status != 0)
                    {
                        NetStatus.ConsumeAndIgnoreLastError();
                        return Array.Empty<ConnectionId>();
                    }
                }
            }

            if (wrote < 0)
                return Array.Empty<ConnectionId>();
            if (wrote > raw.Length)
            {
                count = wrote;
                continue;
            }

            var result = new ConnectionId[wrote];
            for (int i = 0; i < wrote; i++)
                result[i] = new ConnectionId(raw[i]);
            return result;
        }
        return Array.Empty<ConnectionId>();
    }

    public void Stop()
    {
        if (!_active && !_authenticatorHandle.IsAllocated)
            return;

        Exception? stopFailure = null;
        if (_active)
        {
            try
            {
                _lifecycle.Stop();
                _active = false;
            }
            catch (Exception exception)
            {
                stopFailure = exception;
            }
        }

        Exception? revokeFailure = null;
        if (_authenticatorHandle.IsAllocated)
        {
            try
            {
                RevokeAndReleaseAuthenticatorHandle();
            }
            catch (Exception exception)
            {
                revokeFailure = exception;
            }
        }

        if (stopFailure is not null)
            ExceptionDispatchInfo.Capture(stopFailure).Throw();
        if (revokeFailure is not null)
            ExceptionDispatchInfo.Capture(revokeFailure).Throw();
    }

    public void RegisterSend(ulong typeId, ChannelKind channel)
    {
        uint status = NativeMethods.acacia_net_register_send(typeId, (byte)channel);
        if (status == (uint)NetError.Conflict)
        {
            NetStatus.ConsumeAndIgnoreLastError();
            return;
        }
        NetStatus.ThrowIfError(status, "acacia_net_register_send");
    }

    public void RegisterRecv(ulong typeId, ChannelKind channel)
    {
        uint status = NativeMethods.acacia_net_register_recv(typeId, (byte)channel);
        NetStatus.ThrowIfError(status, "acacia_net_register_recv");
    }

    public void SendBytes(ConnectionId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        unsafe
        {
            fixed (byte* ptr = payload)
            {
                uint status = NativeMethods.acacia_net_send_bytes(
                    target.Raw,
                    typeId,
                    (byte)channel,
                    (IntPtr)ptr,
                    payload.Length
                );
                NetStatus.ThrowIfError(status, "acacia_net_send_bytes");
            }
        }
    }

    public void BroadcastBytes(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        unsafe
        {
            fixed (byte* ptr = payload)
            {
                uint status = NativeMethods.acacia_net_broadcast_bytes(
                    typeId,
                    (byte)channel,
                    (IntPtr)ptr,
                    payload.Length
                );
                NetStatus.ThrowIfError(status, "acacia_net_broadcast_bytes");
            }
        }
    }

    public uint RpcSend(ulong typeId, byte targetKind, ulong targetConn, ReadOnlySpan<byte> payload)
    {
        unsafe
        {
            fixed (byte* ptr = payload)
            {
                return NativeMethods.acacia_net_rpc_send(typeId, targetKind, targetConn, (IntPtr)ptr, payload.Length);
            }
        }
    }

    public int InboxLen(ulong typeId)
    {
        unsafe
        {
            int len = 0;
            uint status = NativeMethods.acacia_net_inbox_len(typeId, (IntPtr)(&len));
            if (status != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return 0;
            }
            return len;
        }
    }

    public int InboxNextPayloadLen(ulong typeId)
    {
        unsafe
        {
            int len = 0;
            uint status = NativeMethods.acacia_net_inbox_next_payload_len(typeId, (IntPtr)(&len));
            if (status != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return 0;
            }
            return len;
        }
    }

    public int DrainInbox(
        ulong typeId,
        FfiRawIncoming[] records,
        int recordCapacity,
        byte[] payloadBuffer,
        int payloadCapacity,
        out int payloadUsed
    )
    {
        unsafe
        {
            int written = 0;
            int used = 0;
            fixed (FfiRawIncoming* rp = records)
            fixed (byte* pp = payloadBuffer)
            {
                uint status = NativeMethods.acacia_net_inbox_drain(
                    typeId,
                    (IntPtr)rp,
                    recordCapacity,
                    (IntPtr)pp,
                    payloadCapacity,
                    (IntPtr)(&written),
                    (IntPtr)(&used)
                );
                if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                    payloadUsed = 0;
                    return 0;
                }
            }
            payloadUsed = used;
            return written;
        }
    }

    public ConnectionId LocalClientId
    {
        get
        {
            unsafe
            {
                ulong raw = 0;
                uint status = NativeMethods.acacia_net_local_client_id((IntPtr)(&raw));
                NetStatus.ThrowIfError(status, "acacia_net_local_client_id");
                return new ConnectionId(raw);
            }
        }
    }

    public bool TryGetAuthenticatedIdentity(ConnectionId client, out JoinTicketIdentity? identity)
    {
        identity = null;
        if (!client.IsValid)
            return false;
        unsafe
        {
            FfiAuthenticatedIdentity snapshot = default;
            uint status = NativeMethods.acacia_net_authenticated_identity(client.Raw, (IntPtr)(&snapshot));
            if (status == (uint)NetError.NotConnected)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return false;
            }
            NetStatus.ThrowIfError(status, "acacia_net_authenticated_identity");
            if (
                snapshot.ClaimsLen > JoinTicketWire.MaxClaimsBytes
                || snapshot.IssuedAt > long.MaxValue
                || snapshot.ExpiresAt > long.MaxValue
            )
            {
                throw new BadImageFormatException("Authenticated network ABI returned an invalid principal snapshot.");
            }
            byte* subjectPtr = snapshot.Subject;
            Guid subject = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(subjectPtr, 16));
            byte[] claims = new byte[snapshot.ClaimsLen];
            byte* claimsPtr = snapshot.Claims;
            new ReadOnlySpan<byte>(claimsPtr, snapshot.ClaimsLen).CopyTo(claims);
            identity = new JoinTicketIdentity(
                subject,
                DateTimeOffset.FromUnixTimeSeconds((long)snapshot.IssuedAt),
                DateTimeOffset.FromUnixTimeSeconds((long)snapshot.ExpiresAt),
                claims
            );
            return true;
        }
    }

    public void Dispose()
    {
        if (!_active && !_authenticatorHandle.IsAllocated)
            return;
        try
        {
            Stop();
        }
        catch { }
    }

    internal void AbandonAfterNativeStop()
    {
        _active = false;
        if (_authenticatorHandle.IsAllocated)
            _authenticatorHandle.Free();
        _authenticatorHandle = default;
        _validatorLease = 0;
    }

    private void RevokeAndReleaseAuthenticatorHandle()
    {
        if (!_authenticatorHandle.IsAllocated)
            return;
        _lifecycle.RevokeValidator(_validatorLease);
        ReleaseAuthenticatorHandleAfterRevocation();
    }

    private void ReleaseAuthenticatorHandleAfterRevocation()
    {
        _authenticatorHandle.Free();
        _authenticatorHandle = default;
        _validatorLease = 0;
    }

    internal void AttachAuthorityLeaseForTesting(object authenticator, ulong validatorLease)
    {
        ArgumentNullException.ThrowIfNull(authenticator);
        if (validatorLease == 0)
            throw new ArgumentOutOfRangeException(nameof(validatorLease));
        if (_active || _authenticatorHandle.IsAllocated)
            throw new InvalidOperationException("Native authority lifecycle is already active.");

        _authenticatorHandle = RuntimeGCHandle.Alloc(authenticator);
        _validatorLease = validatorLease;
        _active = true;
    }

    internal bool IsActiveForTesting => _active;

    internal bool HasAuthenticatorHandleForTesting => _authenticatorHandle.IsAllocated;

    private static void ValidateServerOptions(NetworkServerOptions options, NetworkTransportKind transport)
    {
        ArgumentNullException.ThrowIfNull(options);
        if (options.Transport != transport)
            throw new ArgumentException($"Server options must use {transport}.", nameof(options));
        ArgumentNullException.ThrowIfNull(options.Authenticator);
    }

    /// <summary>What the server or host listens on, in listener order. Empty when none runs.</summary>
    internal IReadOnlyList<NetworkEndpoint> BoundEndpoints()
    {
        const string Failure = "Failed to read the bound network endpoints";
        string? text = NativeText.ReadOptional(NativeMethods.acacia_net_bound_endpoints, Failure);
        if (string.IsNullOrEmpty(text))
            return [];
        // No listener path holds a line break, and any other character can be in one.
        string[] lines = text.Split('\n');
        var endpoints = new NetworkEndpoint[lines.Length];
        for (int index = 0; index < lines.Length; index++)
        {
            if (!NetworkEndpoint.TryReadBound(lines[index], out endpoints[index]))
                throw new InvalidOperationException($"{Failure}: endpoint {index} is not in the text form");
        }
        return Array.AsReadOnly(endpoints);
    }

    private void StartAuthority(NetworkServerOptions options, bool hostMode)
    {
        ValidateServerOptions(options, Kind);
        using var pins = new ConfigurationPins();
        var credentials = new List<NetworkServerCredentialSnapshot>();
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(options.Authenticator);
        try
        {
            var listeners = new FfiServerListener[options.Listeners.Count];
            for (int index = 0; index < listeners.Length; index++)
            {
                NetworkListener listener = options.Listeners[index];
                if (listener is { Transport: NetworkTransportKind.Quic, Identity: null })
                {
                    throw new NetException(
                        "a QUIC listener has no server identity: set the launch key `net.quic.identity` or call "
                            + "`NetworkServerOptions.WithQuicIdentity`",
                        NetError.Transport
                    );
                }
                string address = QuicEndpointResolver.ResolveOne(listener.Host, listener.Port).ToString();
                NetworkServerIdentity? identity = listener.Identity ?? listener.WebSocketSecurity?.Identity;
                NetworkServerCredentialSnapshot? snapshot = identity?.CreateCredentialSnapshot();
                if (snapshot is not null)
                    credentials.Add(snapshot);
                var origins = listener.AllowedOrigins.Select(Encoding.UTF8.GetBytes).ToArray();
                listeners[index] = new FfiServerListener
                {
                    Transport = (uint)listener.Transport,
                    Address = pins.Bytes(RuntimeReferenceGuards.GetUtf8Bytes(address, nameof(options))),
                    Path =
                        listener.Transport == NetworkTransportKind.Quic
                            ? default
                            : pins.Bytes(RuntimeReferenceGuards.GetUtf8Bytes(listener.Path, nameof(options))),
                    Origins = pins.Slices(origins),
                    OriginCount = origins.Length,
                    Security = listener.Transport == NetworkTransportKind.Quic ? 1u : listener.WebSocketSecurity!.Mode,
                    Certificates = snapshot is null ? IntPtr.Zero : pins.Slices(snapshot.Certificates),
                    CertificateCount = snapshot?.CertificateCount ?? 0,
                    PrivateKey = snapshot is null ? default : pins.Bytes(snapshot.PrivateKey),
                };
            }
            unsafe
            {
                ulong validatorLease = 0;
                delegate* unmanaged[Cdecl]<IntPtr, IntPtr, int, byte> validator = &ValidateJoinTicket;
                fixed (FfiServerListener* pointer = listeners)
                {
                    uint status = NativeMethods.acacia_net_server_start(
                        (IntPtr)pointer,
                        listeners.Length,
                        hostMode ? (byte)1 : (byte)0,
                        (IntPtr)validator,
                        RuntimeGCHandle.ToIntPtr(handle),
                        (IntPtr)(&validatorLease)
                    );
                    NetStatus.ThrowIfError(status, "acacia_net_server_start");
                }
                if (validatorLease == 0)
                {
                    // A retained callback must keep its GCHandle even if a
                    // broken native library fails to publish its revoke lease.
                    handle = default;
                    throw new BadImageFormatException("Network start returned a zero validator lease.");
                }
                _validatorLease = validatorLease;
            }
            _authenticatorHandle = handle;
            handle = default;
        }
        finally
        {
            if (handle.IsAllocated)
                handle.Free();
            foreach (NetworkServerCredentialSnapshot snapshot in credentials)
                snapshot.Dispose();
        }
    }

    private sealed class ConfigurationPins : IDisposable
    {
        private readonly List<RuntimeGCHandle> _handles = new();

        internal FfiByteSlice Bytes(byte[] bytes) => new() { Ptr = Pin(bytes), Len = bytes.Length };

        internal IntPtr Slices(IReadOnlyList<byte[]> values)
        {
            if (values.Count == 0)
                return IntPtr.Zero;
            var slices = new FfiByteSlice[values.Count];
            for (int i = 0; i < values.Count; i++)
                slices[i] = Bytes(values[i]);
            return Pin(slices);
        }

        private IntPtr Pin(object value)
        {
            RuntimeGCHandle handle = RuntimeGCHandle.Alloc(value, GCHandleType.Pinned);
            _handles.Add(handle);
            return handle.AddrOfPinnedObject();
        }

        public void Dispose()
        {
            foreach (RuntimeGCHandle handle in _handles)
                handle.Free();
        }
    }
}
