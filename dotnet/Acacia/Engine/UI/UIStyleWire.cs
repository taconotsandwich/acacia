using System.Buffers.Binary;

namespace Acacia.Engine.UI;

internal static class UIStyleWire
{
    internal const int MaxListCount = 1024 * 1024;

    internal static void UInt(Span<byte> bytes, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);

    internal static void Float(Span<byte> bytes, float value)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value), "Values must be finite.");
        BinaryPrimitives.WriteSingleLittleEndian(bytes, value);
    }
}
