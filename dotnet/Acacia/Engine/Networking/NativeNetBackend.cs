using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Networking;

internal sealed class NativeNetBackend : INetBackend
{
    private readonly INativeNetBackendLifecycle _lifecycle;
    private bool _active;
    private RuntimeGCHandle _authenticatorHandle;
    private ulong _validatorLease;

    internal NativeNetBackend()
        : this(NativeNetBackendLifecycle.Instance)
    {
    }

    internal NativeNetBackend(INativeNetBackendLifecycle lifecycle)
    {
        _lifecycle = lifecycle ?? throw new ArgumentNullException(nameof(lifecycle));
    }

    public NetworkTransportKind Kind => NetworkTransportKind.Quic;
    public ulong DroppedEventCount => 0;

    public void Tick()
    {
    }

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

    private void StartAuthority(NetworkServerOptions options, bool hostMode)
    {
        ValidateServerOptions(options, NetworkTransportKind.Quic);
        QuicServerIdentity identity = options.QuicIdentity
            ?? throw new ArgumentException("QUIC server identity is required.", nameof(options));
        string host = string.IsNullOrWhiteSpace(options.Host) ? "[::]" : options.Host.Trim();
        string addr = QuicEndpointResolver.ResolveOne(host, options.Port).ToString();
        byte[] utf8 = RuntimeReferenceGuards.GetUtf8Bytes(addr, nameof(options));
        using QuicServerCredentialSnapshot credentials = identity.CreateCredentialSnapshot();
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(options.Authenticator);
        try
        {
            unsafe
            {
                ulong validatorLease = 0;
                delegate* unmanaged[Cdecl]<IntPtr, IntPtr, int, byte> validator = &ValidateJoinTicket;
                uint status = credentials.StartAuthority(
                    utf8,
                    hostMode,
                    (IntPtr)validator,
                    RuntimeGCHandle.ToIntPtr(handle),
                    &validatorLease);
                NetStatus.ThrowIfError(
                    status,
                    hostMode
                        ? "acacia_net_quic_host_authenticated_v1"
                        : "acacia_net_quic_listen_authenticated_v1");
                if (validatorLease == 0)
                {
                    // A successful v1 start must publish a lease. Retain the
                    // GCHandle if a corrupt native library violates that
                    // contract; freeing it could turn a retained callback
                    // into a use-after-free.
                    handle = default;
                    throw new BadImageFormatException(
                        "Authenticated network ABI v1 returned a zero validator lease after a successful start.");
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
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte ValidateJoinTicket(IntPtr context, IntPtr ticketPtr, int ticketLength)
    {
        try
        {
            if (context == IntPtr.Zero
                || ticketPtr == IntPtr.Zero
                || ticketLength is < JoinTicketWire.MinimumTicketBytes or > JoinTicketWire.MaxTicketBytes)
            {
                return 0;
            }
            RuntimeGCHandle handle = RuntimeGCHandle.FromIntPtr(context);
            if (handle.Target is not JoinTicketAuthenticator authenticator)
                return 0;
            unsafe
            {
                return authenticator.TryValidate(
                    new ReadOnlySpan<byte>((void*)ticketPtr, ticketLength),
                    out _) ? (byte)1 : (byte)0;
            }
        }
        catch
        {
            return 0;
        }
    }

    public ClientId Connect(NetworkClientOptions options)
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
                        QuicTrustKind.WebPki => NativeMethods.acacia_net_quic_connect_webpki_authenticated_v1(
                            (IntPtr)addressPtr,
                            address.Length,
                            (IntPtr)serverNamePtr,
                            serverName.Length,
                            (IntPtr)credentialsPtr,
                            credentialSnapshot.Length,
                            (IntPtr)(&outConn)),
                        QuicTrustKind.CustomRoots => ConnectWithCertificateSlices(
                            addressPtr,
                            address.Length,
                            serverNamePtr,
                            serverName.Length,
                            trust.Certificates,
                            credentialsPtr,
                            credentialSnapshot.Length,
                            &outConn),
                        QuicTrustKind.PinnedCertificate => ConnectWithPinnedCertificate(
                            addressPtr,
                            address.Length,
                            serverNamePtr,
                            serverName.Length,
                            trust.Certificates[0],
                            credentialsPtr,
                            credentialSnapshot.Length,
                            &outConn),
                        _ => throw new InvalidOperationException("Unknown QUIC trust policy."),
                    };
                    NetStatus.ThrowIfError(status, $"acacia_net_quic_connect_{trust.Kind}");
                }
                _active = true;
                return new ClientId(outConn);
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
        ulong* outConn)
    {
        var handles = new RuntimeGCHandle[certificates.Count];
        var slices = new FfiByteSlice[certificates.Count];
        try
        {
            for (int i = 0; i < certificates.Count; i++)
            {
                handles[i] = RuntimeGCHandle.Alloc(certificates[i], GCHandleType.Pinned);
                slices[i] = new FfiByteSlice
                {
                    Ptr = handles[i].AddrOfPinnedObject(),
                    Len = certificates[i].Length,
                };
            }
            fixed (FfiByteSlice* rootsPtr = slices)
            {
                return NativeMethods.acacia_net_quic_connect_custom_roots_authenticated_v1(
                    (IntPtr)addressPtr,
                    addressLength,
                    (IntPtr)serverNamePtr,
                    serverNameLength,
                    (IntPtr)rootsPtr,
                    slices.Length,
                    (IntPtr)credentialsPtr,
                    credentialsLength,
                    (IntPtr)outConn);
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
        ulong* outConn)
    {
        fixed (byte* certificatePtr = certificate)
        {
            return NativeMethods.acacia_net_quic_connect_pinned_certificate_authenticated_v1(
                (IntPtr)addressPtr,
                addressLength,
                (IntPtr)serverNamePtr,
                serverNameLength,
                (IntPtr)certificatePtr,
                certificate.Length,
                (IntPtr)credentialsPtr,
                credentialsLength,
                (IntPtr)outConn);
        }
    }

    public void Disconnect(ClientId conn)
    {
        uint status = NativeMethods.acacia_net_disconnect(conn.Raw);
        NetStatus.ThrowIfError(status, "acacia_net_disconnect");
    }

    public IReadOnlyCollection<ClientId> ConnectionsSnapshot()
    {
        int count = 0;
        unsafe
        {
            uint probe = NativeMethods.acacia_net_connections(IntPtr.Zero, 0, (IntPtr)(&count));
            if (probe != 0)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return Array.Empty<ClientId>();
            }
        }
        if (count <= 0)
            return Array.Empty<ClientId>();

        for (int attempt = 0; attempt < 4; attempt++)
        {
            ulong[] raw = new ulong[count];
            int wrote = 0;
            unsafe
            {
                fixed (ulong* p = raw)
                {
                    uint status = NativeMethods.acacia_net_connections(
                        (IntPtr)p,
                        raw.Length,
                        (IntPtr)(&wrote));
                    if (status != 0)
                    {
                        NetStatus.ConsumeAndIgnoreLastError();
                        return Array.Empty<ClientId>();
                    }
                }
            }

            if (wrote < 0)
                return Array.Empty<ClientId>();
            if (wrote > raw.Length)
            {
                count = wrote;
                continue;
            }

            var result = new ClientId[wrote];
            for (int i = 0; i < wrote; i++)
                result[i] = new ClientId(raw[i]);
            return result;
        }
        return Array.Empty<ClientId>();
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

    public void SendBytes(ClientId target, ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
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
                    payload.Length);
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
                    payload.Length);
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

    public int DrainEvents(Span<FfiNetEvent> destination)
    {
        unsafe
        {
            int written = 0;
            fixed (FfiNetEvent* dst = destination)
            {
                uint status = NativeMethods.acacia_net_drain_events(
                    (IntPtr)dst,
                    destination.Length,
                    (IntPtr)(&written));
                if (status != 0)
                {
                    NetStatus.ConsumeAndIgnoreLastError();
                    return 0;
                }
            }
            return written;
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
        out int payloadUsed)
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
                    (IntPtr)(&used));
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

    public ClientId LocalClientId
    {
        get
        {
            unsafe
            {
                ulong raw = 0;
                uint status = NativeMethods.acacia_net_local_client_id((IntPtr)(&raw));
                NetStatus.ThrowIfError(status, "acacia_net_local_client_id");
                return new ClientId(raw);
            }
        }
    }

    public bool TryGetAuthenticatedIdentity(ClientId client, out JoinTicketIdentity? identity)
    {
        identity = null;
        if (!client.IsValid)
            return false;
        unsafe
        {
            FfiAuthenticatedIdentity snapshot = default;
            uint status = NativeMethods.acacia_net_authenticated_identity_v1(
                client.Raw,
                (IntPtr)(&snapshot));
            if (status == (uint)NetError.NotConnected)
            {
                NetStatus.ConsumeAndIgnoreLastError();
                return false;
            }
            NetStatus.ThrowIfError(status, "acacia_net_authenticated_identity_v1");
            if (snapshot.ClaimsLen > JoinTicketWire.MaxClaimsBytes
                || snapshot.IssuedAt > long.MaxValue
                || snapshot.ExpiresAt > long.MaxValue)
            {
                throw new BadImageFormatException(
                    "Authenticated network ABI v1 returned an invalid principal snapshot.");
            }
            byte* subjectPtr = snapshot.Subject;
            Guid subject = new Guid(new ReadOnlySpan<byte>(subjectPtr, 16), bigEndian: true);
            byte[] claims = new byte[snapshot.ClaimsLen];
            byte* claimsPtr = snapshot.Claims;
            new ReadOnlySpan<byte>(claimsPtr, snapshot.ClaimsLen).CopyTo(claims);
            identity = new JoinTicketIdentity(
                subject,
                DateTimeOffset.FromUnixTimeSeconds((long)snapshot.IssuedAt),
                DateTimeOffset.FromUnixTimeSeconds((long)snapshot.ExpiresAt),
                claims);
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
        catch
        {
        }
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
        if (options.Port == 0)
            throw new ArgumentException("Server port must be non-zero.", nameof(options));
        ArgumentNullException.ThrowIfNull(options.Authenticator);
    }
}
