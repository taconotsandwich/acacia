using System.Buffers.Binary;
using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptCollectionCodecTests
{
    private enum ShortEnum : short
    {
        Negative = -7,
        Positive = 42,
    }

    [Fact]
    public void ValueCodecs_RoundTripEverySupportedScalarWidth()
    {
        AssertRoundTrip(0, 12.5f);
        AssertRoundTrip(1, -123456);
        AssertRoundTrip(2, true);
        AssertRoundTrip(3, -44.25d);
        AssertRoundTrip(4, -9_000_000_000L);
        AssertRoundTrip(5, (short)-1234);
        AssertRoundTrip(6, 4_000_000_000U);
        AssertRoundTrip(7, 18_000_000_000UL);
        AssertRoundTrip(8, new Vector2(1.25f, -2.5f));
        AssertRoundTrip(9, new Vector3(1.25f, -2.5f, 3.75f));
        AssertRoundTrip(10, new Vector4(1.25f, -2.5f, 3.75f, -4.5f));
        AssertRoundTrip(11, new Quaternion(1.25f, -2.5f, 3.75f, -4.5f));
        AssertRoundTrip(12, (byte)250);
        AssertRoundTrip(14, (sbyte)-100);
        AssertRoundTrip(15, (ushort)60_000);
        AssertRoundTrip(16, '\ud83d');
        AssertRoundTrip(5, ShortEnum.Negative);
    }

    [Fact]
    public void StringCodec_UsesLengthPrefixedUtf8AndNullSentinel()
    {
        ScriptCollectionCodec<string> codec = ScriptCollectionCodec<string>.CreateValue(13);

        byte[] encoded = codec.Encode("héllo");
        Assert.Equal(encoded.Length - 4, BinaryPrimitives.ReadInt32LittleEndian(encoded));
        Assert.Equal("héllo", codec.Decode(encoded));

        byte[] encodedNull = codec.Encode(null!);
        Assert.Equal(-1, BinaryPrimitives.ReadInt32LittleEndian(encodedNull));
        Assert.Null(codec.Decode(encodedNull));
    }

    [Fact]
    public void ReferenceCodec_RoundTripsRfc4122BytesThroughDelegates()
    {
        Guid expected = Guid.Parse("00112233-4455-6677-8899-aabbccddeeff");
        ScriptCollectionCodec<Guid> codec = ScriptCollectionCodec<Guid>.CreateReference(17, id => id, id => id);

        byte[] encoded = codec.Encode(expected);

        Assert.Equal(
            new byte[] { 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff },
            encoded);
        Assert.Equal(expected, codec.Decode(encoded));
    }

    [Fact]
    public void MathCodecs_UseContiguousLittleEndianFloatLanes()
    {
        Assert.Equal(
            FloatBytes(1.0f, 2.0f),
            ScriptCollectionCodec<Vector2>.CreateValue(8).Encode(new Vector2(1.0f, 2.0f)));
        Assert.Equal(
            FloatBytes(1.0f, 2.0f, 3.0f),
            ScriptCollectionCodec<Vector3>.CreateValue(9).Encode(new Vector3(1.0f, 2.0f, 3.0f)));
        Assert.Equal(
            FloatBytes(1.0f, 2.0f, 3.0f, 4.0f),
            ScriptCollectionCodec<Vector4>.CreateValue(10).Encode(new Vector4(1.0f, 2.0f, 3.0f, 4.0f)));
        Assert.Equal(
            FloatBytes(1.0f, 2.0f, 3.0f, 4.0f),
            ScriptCollectionCodec<Quaternion>.CreateValue(11).Encode(
                new Quaternion(1.0f, 2.0f, 3.0f, 4.0f)));
    }

    [Theory]
    [InlineData(19)]
    [InlineData(23)]
    public void ValueCodec_RejectsUnsupportedTags(byte tag)
        => Assert.Throws<ArgumentOutOfRangeException>(() => ScriptCollectionCodec<int>.CreateValue(tag));

    [Fact]
    public void ValueCodec_RejectsSameWidthTypeTagMismatch()
        => Assert.Throws<InvalidOperationException>(() => ScriptCollectionCodec<int>.CreateValue(0));

    [Fact]
    public void MathCodec_RejectsSameWidthTypeAndMalformedPayloads()
    {
        Assert.Throws<InvalidOperationException>(
            () => ScriptCollectionCodec<Vector2>.CreateValue(3));
        Assert.Throws<InvalidOperationException>(
            () => ScriptCollectionCodec<Vector4>.CreateValue(11));

        ScriptCollectionCodec<Vector3> codec = ScriptCollectionCodec<Vector3>.CreateValue(9);
        Assert.Throws<InvalidOperationException>(() => codec.Decode(new byte[16]));
    }

    [Fact]
    public void ComparerPolicy_AcceptsDefaultAndOrdinalOnly()
    {
        ScriptCollectionComparer.RequireSupported(EqualityComparer<int>.Default, "value");
        ScriptCollectionComparer.RequireSupported(EqualityComparer<string>.Default, "value");
        ScriptCollectionComparer.RequireSupported(StringComparer.Ordinal, "value");

        Assert.Throws<NotSupportedException>(
            () => ScriptCollectionComparer.RequireSupported(StringComparer.OrdinalIgnoreCase, "value"));
        Assert.Throws<NotSupportedException>(
            () => ScriptCollectionComparer.RequireSupported(new AlwaysEqualComparer<int>(), "value"));
    }

    private static void AssertRoundTrip<T>(byte tag, T value)
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateValue(tag);
        Assert.Equal(value, codec.Decode(codec.Encode(value)));
    }

    private static byte[] FloatBytes(params float[] values)
    {
        byte[] bytes = new byte[values.Length * sizeof(float)];
        for (int i = 0; i < values.Length; i++)
        {
            BinaryPrimitives.WriteSingleLittleEndian(
                bytes.AsSpan(i * sizeof(float), sizeof(float)),
                values[i]);
        }
        return bytes;
    }

    private sealed class AlwaysEqualComparer<T> : IEqualityComparer<T>
    {
        public bool Equals(T? x, T? y) => true;

        public int GetHashCode(T obj) => 0;
    }
}
