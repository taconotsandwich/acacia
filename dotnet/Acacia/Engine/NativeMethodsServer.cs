using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiServerListener
{
    internal uint Transport;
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
    internal static partial uint acacia_net_server_start(
        IntPtr listeners,
        int listenerCount,
        byte host,
        IntPtr validator,
        IntPtr validatorContext,
        IntPtr outValidatorLease);
}
