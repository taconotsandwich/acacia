#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Buffers.Binary;

namespace Acacia.Engine.Http;

internal ref struct HttpNativeFrameReader
{
    private readonly ReadOnlySpan<byte> _frame;
    private int _offset;

    internal HttpNativeFrameReader(ReadOnlySpan<byte> frame)
    {
        _frame = frame;
        _offset = 0;
    }

    internal bool IsEmpty => _offset == _frame.Length;

    internal byte ReadByte() => ReadBytes(1)[0];

    internal ushort ReadUInt16() => BinaryPrimitives.ReadUInt16LittleEndian(ReadBytes(2));

    internal uint ReadUInt32() => BinaryPrimitives.ReadUInt32LittleEndian(ReadBytes(4));

    internal ulong ReadUInt64() => BinaryPrimitives.ReadUInt64LittleEndian(ReadBytes(8));

    internal int ReadLength()
    {
        uint value = ReadUInt32();
        if (value > int.MaxValue)
            throw new InvalidDataException("Native HTTP frame length exceeds managed addressable memory.");
        return (int)value;
    }

    internal string ReadUtf8(int length) =>
        RuntimeReferenceGuards.StrictUtf8.GetString(ReadBytes(length));

    internal ReadOnlySpan<byte> ReadBytes(int length)
    {
        if (length < 0 || length > _frame.Length - _offset)
            throw new InvalidDataException("Native HTTP frame is truncated.");
        ReadOnlySpan<byte> result = _frame.Slice(_offset, length);
        _offset += length;
        return result;
    }
}
#endif
