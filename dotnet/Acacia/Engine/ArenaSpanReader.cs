using System.Buffers.Binary;

namespace Acacia.Engine;

internal ref struct ArenaSpanReader
{
    private ReadOnlySpan<byte> _bytes;

    internal ArenaSpanReader(ReadOnlySpan<byte> bytes) => _bytes = bytes;

    internal readonly int Remaining => _bytes.Length;

    internal byte ReadU8()
    {
        byte v = _bytes[0];
        _bytes = _bytes[1..];
        return v;
    }

    internal ushort ReadU16()
    {
        ushort v = BinaryPrimitives.ReadUInt16LittleEndian(_bytes);
        _bytes = _bytes[2..];
        return v;
    }

    internal uint ReadU32()
    {
        uint v = BinaryPrimitives.ReadUInt32LittleEndian(_bytes);
        _bytes = _bytes[4..];
        return v;
    }

    internal int ReadI32()
    {
        int v = BinaryPrimitives.ReadInt32LittleEndian(_bytes);
        _bytes = _bytes[4..];
        return v;
    }

    internal ulong ReadU64()
    {
        ulong v = BinaryPrimitives.ReadUInt64LittleEndian(_bytes);
        _bytes = _bytes[8..];
        return v;
    }

    internal long ReadI64()
    {
        long v = BinaryPrimitives.ReadInt64LittleEndian(_bytes);
        _bytes = _bytes[8..];
        return v;
    }

    internal float ReadF32()
    {
        float v = BinaryPrimitives.ReadSingleLittleEndian(_bytes);
        _bytes = _bytes[4..];
        return v;
    }

    internal double ReadF64()
    {
        double v = BinaryPrimitives.ReadDoubleLittleEndian(_bytes);
        _bytes = _bytes[8..];
        return v;
    }

    internal ReadOnlySpan<byte> ReadRaw()
    {
        int len = checked((int)ReadU32());
        ReadOnlySpan<byte> slice = _bytes[..len];
        _bytes = _bytes[len..];
        return slice;
    }

    internal string ReadString()
    {
        ReadOnlySpan<byte> raw = ReadRaw();
        return raw.IsEmpty ? string.Empty : RuntimeReferenceGuards.StrictUtf8.GetString(raw);
    }

    internal ReadOnlySpan<byte> ReadBytes(int count)
    {
        ReadOnlySpan<byte> slice = _bytes[..count];
        _bytes = _bytes[count..];
        return slice;
    }
}
