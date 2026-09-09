using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Networking;

internal sealed partial class NativeNetBackend
{
    private void StartAuthority(NetworkServerOptions options, bool hostMode)
    {
        ValidateServerOptions(options, Kind);
        string host = string.IsNullOrWhiteSpace(options.Host) ? "[::]" : options.Host.Trim();
        string addr = QuicEndpointResolver.ResolveOne(host, options.Port).ToString();
        byte[] utf8 = RuntimeReferenceGuards.GetUtf8Bytes(addr, nameof(options));
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(options.Authenticator);
        try
        {
            unsafe
            {
                ulong validatorLease = 0;
                delegate* unmanaged[Cdecl]<IntPtr, IntPtr, int, byte> validator = &ValidateJoinTicket;
                uint status;
                if (options.Transport == NetworkTransportKind.WebSocket)
                {
                    status = StartWebSocket(options, utf8, hostMode, (IntPtr)validator,
                        RuntimeGCHandle.ToIntPtr(handle), &validatorLease);
                }
                else
                {
                    NetworkServerIdentity identity = options.QuicIdentity
                        ?? throw new ArgumentException("QUIC server identity is required.", nameof(options));
                    using NetworkServerCredentialSnapshot credentials = identity.CreateCredentialSnapshot();
                    status = credentials.StartAuthority(utf8, hostMode, (IntPtr)validator,
                        RuntimeGCHandle.ToIntPtr(handle), &validatorLease);
                }
                NetStatus.ThrowIfError(status, "native network authority start");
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
        }
    }

    private static unsafe uint StartWebSocket(
        NetworkServerOptions options, byte[] address, bool hostMode,
        IntPtr validator, IntPtr context, ulong* output)
    {
        WebSocketServerSecurity security = options.WebSocketSecurity
            ?? throw new ArgumentException("WebSocket server security is required.", nameof(options));
        using NetworkServerCredentialSnapshot? identity = security.Identity?.CreateCredentialSnapshot();
        using var pins = new ConfigurationPins();
        var origins = options.AllowedOrigins.Select(Encoding.UTF8.GetBytes).ToArray();
        var ffi = new FfiWebSocketServerOptions
        {
            Address = pins.Bytes(address),
            Path = pins.Bytes(RuntimeReferenceGuards.GetUtf8Bytes(options.Path, nameof(options))),
            Origins = pins.Slices(origins),
            OriginCount = origins.Length,
            Security = security.Mode,
            Certificates = identity is null ? IntPtr.Zero : pins.Slices(identity.Certificates),
            CertificateCount = identity?.CertificateCount ?? 0,
            PrivateKey = identity is null ? default : pins.Bytes(identity.PrivateKey),
        };
        return NativeMethods.acacia_net_websocket_start(
            in ffi, hostMode ? (byte)1 : (byte)0, validator, context, (IntPtr)output);
    }

    private sealed class ConfigurationPins : IDisposable
    {
        private readonly List<RuntimeGCHandle> _handles = new();

        internal FfiByteSlice Bytes(byte[] bytes) => new() { Ptr = Pin(bytes), Len = bytes.Length };

        internal IntPtr Slices(IReadOnlyList<byte[]> values)
        {
            if (values.Count == 0) return IntPtr.Zero;
            var slices = new FfiByteSlice[values.Count];
            for (int i = 0; i < values.Count; i++) slices[i] = Bytes(values[i]);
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
            foreach (RuntimeGCHandle handle in _handles) handle.Free();
        }
    }
}
