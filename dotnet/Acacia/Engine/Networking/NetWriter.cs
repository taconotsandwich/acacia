// Hand-written network codecs. A struct that implements INetSerializable is
// written and read by its own methods wherever a message, struct or RPC sends
// it, in place of the codec the generator would build from its fields.
// NetWriter and NetReader expose the postcard primitives those methods need;
// the generated code reaches them through Write and Read below.

using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Networking;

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
