using System.Runtime.InteropServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiAssetRef
{
    internal unsafe fixed byte Bytes[16];

    internal Guid ToGuid()
    {
        unsafe
        {
            fixed (byte* ptr = Bytes)
            {
                return UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(ptr, 16));
            }
        }
    }

    internal static FfiAssetRef FromGuid(Guid guid)
    {
        var result = new FfiAssetRef();
        unsafe
        {
            byte* ptr = result.Bytes;
            UuidConvert.ToBigEndian(guid, new Span<byte>(ptr, 16));
        }
        return result;
    }
}
