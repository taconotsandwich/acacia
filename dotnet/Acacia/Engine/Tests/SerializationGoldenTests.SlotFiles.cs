using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Persistence;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SerializationGoldenTests
{
    /// <summary>
    /// The data version, timestamp, metadata, thumbnail and payload of the save slot file at
    /// <paramref name="relativePath"/>.
    /// </summary>
    private static SlotFileParts SlotFile(string relativePath)
    {
        var slot = new StoredBytes(SerializationFixtures.Read(relativePath));

        // Magic, format, data version, timestamp, metadata pairs, the thumbnail, then the payload.
        Assert.Equal("ACSV", slot.Ascii(4));
        Assert.Equal(0u, slot.U32());
        int dataVersion = checked((int)slot.U32());
        long timestamp = slot.I64();
        var metadata = new Dictionary<string, string>();
        for (uint index = slot.U32(); index > 0; index--)
            metadata.Add(slot.Str32(), slot.Str32());
        SaveThumbnail? thumbnail = null;
        byte flag = slot.Bytes(1)[0];
        Assert.InRange(flag, (byte)0, (byte)1);
        if (flag == 1)
        {
            int width = checked((int)slot.U32());
            int height = checked((int)slot.U32());
            thumbnail = new SaveThumbnail(width, height, slot.Bytes(checked((uint)(width * height * 4))));
        }
        byte[] payload = slot.Bytes(slot.U32());
        slot.End();
        return new SlotFileParts(dataVersion, timestamp, metadata, thumbnail, payload);
    }

    private sealed record SlotFileParts(
        int DataVersion,
        long Timestamp,
        Dictionary<string, string> Metadata,
        SaveThumbnail? Thumbnail,
        byte[] Payload
    );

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
