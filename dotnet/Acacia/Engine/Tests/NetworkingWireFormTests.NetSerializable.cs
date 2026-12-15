using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

// The bytes a hand-written codec writes through every NetWriter primitive.
// This suite authors the fixture; the Rust suite
// (crates/acacia-net/tests/integration/net_core/net_serializable.rs) reads it
// with a Rust NetSerializable that mirrors Packed, so NetWriter and NetReader
// match their Rust mirrors byte for byte.
public partial class NetworkingWireFormTests
{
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
        public EntityRef Target;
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
            writer.WriteEntityRef(Target);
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
            Target = reader.ReadEntityRef();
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
        NetWriter.Write(ref writer, SamplePacked());
        writer.WriteU8(After);

        byte[] fixture = SerializationFixtures.AssertBytes("net/netserializable.bin", writer.ToArray());

        var reader = new PostcardReader(fixture);
        Assert.Equal(Before, reader.ReadU8());
        Packed read = NetReader.Read<Packed>(ref reader);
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
