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
        using var pins = new ConfigurationPins();
        var credentials = new List<NetworkServerCredentialSnapshot>();
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(options.Authenticator);
        try
        {
            var listeners = new FfiServerListener[options.Listeners.Count];
            for (int index = 0; index < listeners.Length; index++)
            {
                NetworkListener listener = options.Listeners[index];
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
