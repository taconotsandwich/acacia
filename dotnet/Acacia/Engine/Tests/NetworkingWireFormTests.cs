using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The wire forms of the engine types messages and RPCs send. The fixtures are
/// authored by the Rust suite
/// (<c>crates/acacia-net/tests/integration/net_core/codec.rs</c>) from
/// <c>Option&lt;NetworkEntityId&gt;</c>, <c>AssetId</c>, <c>uuid::Uuid</c> and
/// fixed arrays of <c>u8</c>, <c>i32</c> and <c>f32</c>, so the engine and
/// framework value types read and write the bytes their Rust mirrors do.
/// </summary>
public partial class NetworkingWireFormTests
{
    private static readonly AssetId IconId = new(Guid.Parse("5f0c1e2d-3b4a-4c5d-8e6f-708192a3b4c5"));

    [Fact]
    public void EngineReferenceTypesMatchTheRustFixture()
    {
        var writer = new PostcardWriter(96);
        writer.WriteNetworkEntityId(42);
        writer.WriteEntity(default);
        writer.WriteSeqLen(2);
        writer.WriteNetworkEntityId(300);
        writer.WriteNetworkEntityId(0);
        writer.WriteAssetId(IconId);
        writer.WriteAssetId(AssetId.Empty);
        writer.WriteSeqLen(1);
        writer.WriteAssetId(IconId);
        writer.WriteColor(new Color(1f, 0.5f, 0.25f, 1f));
        writer.WriteSeqLen(1);
        writer.WriteColor(Color.Clear);

        byte[] fixture = SerializationFixtures.AssertShared("net/engine_references.bin", writer.ToArray());

        var reader = new PostcardReader(fixture);
        Assert.Equal(42UL, reader.ReadNetworkEntityId());
        Assert.Equal(default, reader.ReadEntity());
        Assert.Equal(2, reader.ReadSeqLen());
        Assert.Equal(300UL, reader.ReadNetworkEntityId());
        Assert.Equal(0UL, reader.ReadNetworkEntityId());
        Assert.Equal(IconId, reader.ReadAssetId());
        Assert.Equal(AssetId.Empty, reader.ReadAssetId());
        Assert.Equal(1, reader.ReadSeqLen());
        Assert.Equal(IconId, reader.ReadAssetId());
        Assert.Equal(new Color(1f, 0.5f, 0.25f, 1f), reader.ReadColor());
        Assert.Equal(1, reader.ReadSeqLen());
        Assert.Equal(Color.Clear, reader.ReadColor());
        Assert.True(reader.IsExhausted);
    }

    [Fact]
    public void ValueTypesMatchTheRustFixture()
    {
        var transform = Matrix4x4.CreateTranslation(5f, 6f, 7f);
        var writer = new PostcardWriter(160);
        writer.WriteGuid(IconId.Value);
        writer.WriteSeqLen(1);
        writer.WriteGuid(Guid.Empty);
        writer.WriteColor32(new Color32(255, 128, 0, 64));
        writer.WriteVector2Int(new Vector2Int(-1, 2));
        writer.WriteVector3Int(new Vector3Int(3, -4, 70_000));
        writer.WriteRect(new Rect(0.5f, -1f, 2f, 3f));
        writer.WriteRectInt(new RectInt(new Vector2Int(-2, 5), new Vector2Int(3, 4)));
        writer.WriteMatrix4x4(transform);

        byte[] fixture = SerializationFixtures.AssertShared("net/value_types.bin", writer.ToArray());

        var reader = new PostcardReader(fixture);
        Assert.Equal(IconId.Value, reader.ReadGuid());
        Assert.Equal(1, reader.ReadSeqLen());
        Assert.Equal(Guid.Empty, reader.ReadGuid());
        Assert.Equal(new Color32(255, 128, 0, 64), reader.ReadColor32());
        Assert.Equal(new Vector2Int(-1, 2), reader.ReadVector2Int());
        Assert.Equal(new Vector3Int(3, -4, 70_000), reader.ReadVector3Int());
        Assert.Equal(new Rect(0.5f, -1f, 2f, 3f), reader.ReadRect());
        Assert.Equal(new RectInt(new Vector2Int(-2, 5), new Vector2Int(3, 4)), reader.ReadRectInt());
        Assert.Equal(transform, reader.ReadMatrix4x4());
        Assert.True(reader.IsExhausted);
    }

    [Fact]
    public void MalformedEngineReferencesAreRejected()
    {
        static void EntityId(byte[] bytes) => new PostcardReader(bytes).ReadNetworkEntityId();
        static void Asset(byte[] bytes) => new PostcardReader(bytes).ReadAssetId();
        static void Tint(byte[] bytes) => new PostcardReader(bytes).ReadColor();

        var zeroId = Assert.Throws<InvalidOperationException>(() => EntityId(new byte[] { 0x01, 0x00 }));
        Assert.Contains("network id 0", zeroId.Message, StringComparison.Ordinal);
        var shortAsset = Assert.Throws<InvalidOperationException>(() => Asset(new byte[] { 0x0F }));
        Assert.Contains("16 bytes", shortAsset.Message, StringComparison.Ordinal);

        var color = new PostcardWriter(16);
        color.WriteF32(2f);
        color.WriteF32(0f);
        color.WriteF32(0f);
        color.WriteF32(1f);
        byte[] outOfRange = color.ToArray();
        Assert.Throws<ArgumentOutOfRangeException>(() => Tint(outOfRange));

        static void Cells(byte[] bytes) => new PostcardReader(bytes).ReadRectInt();
        var cells = new PostcardWriter(16);
        cells.WriteI32(0);
        cells.WriteI32(0);
        cells.WriteI32(-1);
        cells.WriteI32(1);
        byte[] negativeSize = cells.ToArray();
        Assert.Throws<ArgumentOutOfRangeException>(() => Cells(negativeSize));
    }

    // The bytes a hand-written codec writes through every NetWriter primitive.
    // This suite authors the fixture; the Rust suite
    // (crates/acacia-net/tests/integration/net_core/net_serializable.rs) reads it
    // with a Rust NetSerializable that mirrors Packed, so NetWriter and NetReader
    // match their Rust mirrors byte for byte.
    private const byte Before = 0xA5;
    private const byte After = 0x5A;

    private struct Packed : INetSerializable
    {
        public bool Flag;
        public byte Small;
        public sbyte Tiny;
        public ushort Short;
        public short SignedShort;
        public uint Word;
        public int SignedWord;
        public ulong Long;
        public long SignedLong;
        public float Single;
        public double Double;
        public string Text;
        public byte[] Bytes;
        public int[] Numbers;
        public ushort? Present;
        public ushort? Absent;
        public Entity Target;
        public AssetId Icon;
        public Color Tint;

        /// <summary>What <see cref="NetReader.Remaining"/> said as Read began; never written.</summary>
        public int RemainingAtRead;

        public void Write(ref NetWriter writer)
        {
            writer.WriteBool(Flag);
            writer.WriteU8(Small);
            writer.WriteI8(Tiny);
            writer.WriteU16(Short);
            writer.WriteI16(SignedShort);
            writer.WriteU32(Word);
            writer.WriteI32(SignedWord);
            writer.WriteU64(Long);
            writer.WriteI64(SignedLong);
            writer.WriteF32(Single);
            writer.WriteF64(Double);
            writer.WriteString(Text);
            writer.WriteBytes(Bytes);
            writer.WriteSeqLen(Numbers.Length);
            foreach (int number in Numbers)
                writer.WriteI32(number);
            WriteOption(ref writer, Present);
            WriteOption(ref writer, Absent);
            writer.WriteEntity(Target);
            writer.WriteAssetId(Icon);
            writer.WriteColor(Tint);
        }

        public void Read(ref NetReader reader)
        {
            RemainingAtRead = reader.Remaining;
            Flag = reader.ReadBool();
            Small = reader.ReadU8();
            Tiny = reader.ReadI8();
            Short = reader.ReadU16();
            SignedShort = reader.ReadI16();
            Word = reader.ReadU32();
            SignedWord = reader.ReadI32();
            Long = reader.ReadU64();
            SignedLong = reader.ReadI64();
            Single = reader.ReadF32();
            Double = reader.ReadF64();
            Text = reader.ReadString();
            Bytes = reader.ReadBytes();
            int count = reader.ReadSeqLen();
            if (count > reader.Remaining)
                throw new InvalidOperationException("more numbers than bytes left");
            Numbers = new int[count];
            for (int index = 0; index < count; index++)
                Numbers[index] = reader.ReadI32();
            Present = ReadOption(ref reader);
            Absent = ReadOption(ref reader);
            Target = reader.ReadEntity();
            Icon = reader.ReadAssetId();
            Tint = reader.ReadColor();
        }

        private static void WriteOption(ref NetWriter writer, ushort? value)
        {
            writer.WriteOptionTag(value.HasValue);
            if (value.HasValue)
                writer.WriteU16(value.Value);
        }

        private static ushort? ReadOption(ref NetReader reader) => reader.ReadOptionTag() ? reader.ReadU16() : null;
    }

    private static Packed SamplePacked() =>
        new()
        {
            Flag = true,
            Small = 200,
            Tiny = -5,
            Short = 60000,
            SignedShort = -300,
            Word = 70000,
            SignedWord = -123456,
            Long = ulong.MaxValue,
            SignedLong = long.MinValue,
            Single = 1.5f,
            Double = -0.25,
            Text = "héllo",
            Bytes = new byte[] { 1, 2, 3 },
            Numbers = new[] { -1, 2, 300 },
            Present = 9,
            Absent = null,
            Target = default,
            Icon = IconId,
            Tint = new Color(1f, 0.5f, 0.25f, 1f),
        };

    [Fact]
    public void NetSerializableWritesTheSharedFixture()
    {
        var writer = new PostcardWriter(128);
        writer.WriteU8(Before);
        NetCodec.Write(ref writer, SamplePacked());
        writer.WriteU8(After);

        byte[] fixture = SerializationFixtures.AssertBytes("net/netserializable.bin", writer.ToArray());

        var reader = new PostcardReader(fixture);
        Assert.Equal(Before, reader.ReadU8());
        Packed read = NetCodec.Read<Packed>(ref reader);
        Assert.Equal(After, reader.ReadU8());
        Assert.True(reader.IsExhausted);

        Packed expected = SamplePacked();
        Assert.Equal(fixture.Length - 1, read.RemainingAtRead);
        Assert.Equal(
            (
                expected.Flag,
                expected.Small,
                expected.Tiny,
                expected.Short,
                expected.SignedShort,
                expected.Word,
                expected.SignedWord
            ),
            (read.Flag, read.Small, read.Tiny, read.Short, read.SignedShort, read.Word, read.SignedWord)
        );
        Assert.Equal(
            (expected.Long, expected.SignedLong, expected.Single, expected.Double, expected.Text),
            (read.Long, read.SignedLong, read.Single, read.Double, read.Text)
        );
        Assert.Equal(expected.Bytes, read.Bytes);
        Assert.Equal(expected.Numbers, read.Numbers);
        Assert.Equal(
            (expected.Present, expected.Absent, expected.Target, expected.Icon, expected.Tint),
            (read.Present, read.Absent, read.Target, read.Icon, read.Tint)
        );
    }

    [Fact]
    public void NetSerializableSignatureHashMatchesTheRustSuite()
    {
        // The arguments of SourceGeneratorTests.NetworkingCustom's RPC; the
        // Rust suite pins the same hash from rpc_signature_id.
        Assert.Equal(
            0x98E3E40880BEF614UL,
            XxHash3.HashUtf8("acacia.rpc:netserializable<Game.Packed>,seq<netserializable<Game.Versioned>>")
        );
    }
}
