#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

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
#endif
