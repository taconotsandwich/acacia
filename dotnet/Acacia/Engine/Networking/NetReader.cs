// Hand-written network codecs. A struct that implements INetSerializable is
// written and read by its own methods wherever a message, struct or RPC sends
// it, in place of the codec the generator would build from its fields.
// NetWriter and NetReader expose the postcard primitives those methods need;
// the generated code reaches them through Write and Read below.

using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Networking;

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

    /// <summary>
    /// Reads the varint length of a sequence; check it against <see cref="Remaining"/> before allocating.
    /// </summary>
    public int ReadSeqLen() => _reader.ReadSeqLen();

    /// <summary>Reads the tag of an option: true when a value follows.</summary>
    public bool ReadOptionTag() => _reader.ReadOptionTag();

    public EntityRef ReadEntityRef() => _reader.ReadEntityRef();

    public AssetId ReadAssetId() => _reader.ReadAssetId();

    public Color ReadColor() => _reader.ReadColor();
}
