using System.Buffers.Binary;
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

    [Theory]
    [InlineData(8)]
    [InlineData(9)]
    [InlineData(10)]
    [InlineData(11)]
    [InlineData(19)]
    public void ValueCodec_RejectsUnsupportedTags(byte tag)
        => Assert.Throws<ArgumentOutOfRangeException>(() => ScriptCollectionCodec<int>.CreateValue(tag));

    [Fact]
    public void ValueCodec_RejectsSameWidthTypeTagMismatch()
        => Assert.Throws<InvalidOperationException>(() => ScriptCollectionCodec<int>.CreateValue(0));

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

    private sealed class AlwaysEqualComparer<T> : IEqualityComparer<T>
    {
        public bool Equals(T? x, T? y) => true;

        public int GetHashCode(T obj) => 0;
    }
}
