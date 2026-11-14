// Hand-written network codecs. A struct that implements INetSerializable is
// written and read by its own methods wherever a message, struct or RPC sends
// it, in place of the codec the generator would build from its fields.
// NetWriter and NetReader expose the postcard primitives those methods need;
// the generated code reaches them through Write and Read below.

using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Networking;

/// <summary>A struct that writes and reads its own wire form.</summary>
public interface INetSerializable
{
    /// <summary>Writes the value.</summary>
    void Write(ref NetWriter writer);

    /// <summary>Reads the value <see cref="Write"/> wrote, into a default instance.</summary>
    void Read(ref NetReader reader);
}

/// <summary>Writes the postcard primitives of a hand-written codec.</summary>
public ref struct NetWriter
{
    private PostcardWriter _writer;

    private NetWriter(PostcardWriter writer) => _writer = writer;

    /// <summary>Writes <paramref name="value"/> with its own codec. Generated code calls this.</summary>
    public static void Write<T>(ref PostcardWriter writer, T value)
        where T : struct, INetSerializable
    {
        var net = new NetWriter(writer);
        value.Write(ref net);
        writer = net._writer;
    }

    public void WriteBool(bool value) => _writer.WriteBool(value);
    public void WriteU8(byte value) => _writer.WriteU8(value);
    public void WriteI8(sbyte value) => _writer.WriteI8(value);
    public void WriteU16(ushort value) => _writer.WriteU16(value);
    public void WriteI16(short value) => _writer.WriteI16(value);
    public void WriteU32(uint value) => _writer.WriteU32(value);
    public void WriteI32(int value) => _writer.WriteI32(value);
    public void WriteU64(ulong value) => _writer.WriteU64(value);
    public void WriteI64(long value) => _writer.WriteI64(value);
    public void WriteF32(float value) => _writer.WriteF32(value);
    public void WriteF64(double value) => _writer.WriteF64(value);
    public void WriteString(string value) => _writer.WriteString(value);

    /// <summary>Writes bytes behind their varint length.</summary>
    public void WriteBytes(ReadOnlySpan<byte> bytes) => _writer.WriteByteSlice(bytes);

    /// <summary>Writes the varint length of a sequence whose elements follow.</summary>
    public void WriteSeqLen(int length) => _writer.WriteSeqLen(length);

    /// <summary>Writes the tag of an option: a present value follows it.</summary>
    public void WriteOptionTag(bool isSome) => _writer.WriteOptionTag(isSome);

    public void WriteEntityRef(EntityRef value) => _writer.WriteEntityRef(value);
    public void WriteAssetId(AssetId value) => _writer.WriteAssetId(value);
    public void WriteColor(Color value) => _writer.WriteColor(value);
}

/// <summary>Reads the postcard primitives of a hand-written codec.</summary>
public ref struct NetReader
{
    private PostcardReader _reader;

    private NetReader(PostcardReader reader) => _reader = reader;

    /// <summary>Reads a value with its own codec. Generated code calls this.</summary>
    public static T Read<T>(ref PostcardReader reader)
        where T : struct, INetSerializable
    {
        var net = new NetReader(reader);
        T value = default;
        value.Read(ref net);
        reader = net._reader;
        return value;
    }

    /// <summary>The bytes left to read, which bound how many elements a sequence can hold.</summary>
    public int Remaining => _reader.Remaining;

    public bool ReadBool() => _reader.ReadBool();
    public byte ReadU8() => _reader.ReadU8();
    public sbyte ReadI8() => _reader.ReadI8();
    public ushort ReadU16() => _reader.ReadU16();
    public short ReadI16() => _reader.ReadI16();
    public uint ReadU32() => _reader.ReadU32();
    public int ReadI32() => _reader.ReadI32();
    public ulong ReadU64() => _reader.ReadU64();
    public long ReadI64() => _reader.ReadI64();
    public float ReadF32() => _reader.ReadF32();
    public double ReadF64() => _reader.ReadF64();
    public string ReadString() => _reader.ReadString();

    /// <summary>Reads bytes behind their varint length.</summary>
    public byte[] ReadBytes() => _reader.ReadByteSlice();

    /// <summary>Reads the varint length of a sequence; check it against <see cref="Remaining"/> before allocating.</summary>
    public int ReadSeqLen() => _reader.ReadSeqLen();

    /// <summary>Reads the tag of an option: true when a value follows.</summary>
    public bool ReadOptionTag() => _reader.ReadOptionTag();

    public EntityRef ReadEntityRef() => _reader.ReadEntityRef();
    public AssetId ReadAssetId() => _reader.ReadAssetId();
    public Color ReadColor() => _reader.ReadColor();
}
