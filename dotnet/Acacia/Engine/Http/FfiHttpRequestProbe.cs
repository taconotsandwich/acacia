#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Runtime.InteropServices;

namespace Acacia.Engine.Http;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpRequestProbe
{
    internal ulong Generation;
    internal ulong RequestId;
    internal ulong RequiredBytes;
}
#endif
