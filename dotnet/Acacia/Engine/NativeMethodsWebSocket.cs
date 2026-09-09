using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiWebSocketServerOptions
{
    internal FfiByteSlice Address;
    internal FfiByteSlice Path;
    internal IntPtr Origins;
    internal int OriginCount;
    internal uint Security;
    internal IntPtr Certificates;
    internal int CertificateCount;
    internal FfiByteSlice PrivateKey;
}

internal static partial class NativeMethods
{
    [LibraryImport(NetLibName)]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial uint acacia_net_websocket_start(
        in FfiWebSocketServerOptions options,
        byte host,
        IntPtr validator,
        IntPtr validatorContext,
        IntPtr outValidatorLease);
}
