using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Persistence;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SerializationGoldenTests
{
    /// <summary>The timestamp, metadata and payload of the save slot file at <paramref name="relativePath"/>.</summary>
    private static (long Timestamp, Dictionary<string, string> Metadata, byte[] Payload) SlotFile(string relativePath)
    {
        var slot = new StoredBytes(SerializationFixtures.Read(relativePath));

        // Magic, format, schema, timestamp, metadata pairs, then the payload.
        Assert.Equal("ACSV", slot.Ascii(4));
        Assert.Equal(1u, slot.U32());
        Assert.Equal((uint)SaveSystem.SaveSchema, slot.U32());
        long timestamp = slot.I64();
        var metadata = new Dictionary<string, string>();
        for (uint index = slot.U32(); index > 0; index--)
            metadata.Add(slot.Str32(), slot.Str32());
        byte[] payload = slot.Bytes(slot.U32());
        slot.End();
        return (timestamp, metadata, payload);
    }

    private sealed class StoredBytes(byte[] bytes)
    {
        private int _offset;

        public string Ascii(int length) => Encoding.ASCII.GetString(Bytes((uint)length));

        public uint U32() => BinaryPrimitives.ReadUInt32LittleEndian(Bytes(4));

        public ulong U64() => BinaryPrimitives.ReadUInt64LittleEndian(Bytes(8));

        public long I64() => BinaryPrimitives.ReadInt64LittleEndian(Bytes(8));

        public string Str32() => Encoding.UTF8.GetString(Bytes(U32()));

        public byte[] Bytes(uint length)
        {
            byte[] slice = bytes.AsSpan(_offset, checked((int)length)).ToArray();
            _offset += slice.Length;
            return slice;
        }

        public void End() => Assert.Equal(bytes.Length, _offset);
    }
}
