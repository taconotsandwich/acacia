using System.Buffers.Binary;
using System.Numerics;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptCollectionCodecTests
{
    private enum ShortEnum : short
    {
        Negative = -7,
        Positive = 42,
    }

    private readonly record struct AggregateValue(int Number);
    private readonly record struct AggregateNodeValue(Node? Value);

    private readonly struct AggregateEqualityTrap : IEquatable<AggregateEqualityTrap>
    {
        internal AggregateEqualityTrap(int serialized, int ignored)
        {
            Serialized = serialized;
            Ignored = ignored;
        }

        internal int Serialized { get; }
        internal int Ignored { get; }
        public bool Equals(AggregateEqualityTrap other) => Ignored == other.Ignored;
        public override bool Equals(object? obj) => obj is AggregateEqualityTrap other && Equals(other);
        public override int GetHashCode() => Ignored;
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
    public void Aggregate_weaver_api_is_hidden_and_keeps_one_canonical_codec_surface()
    {
        System.Reflection.MethodInfo beginWrite = typeof(AcaciaScript).GetMethod(
            nameof(AcaciaScript.BeginAggregateWrite),
            System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Static)!;
        System.Reflection.MethodInfo beginRead = typeof(AcaciaScript).GetMethod(
            nameof(AcaciaScript.BeginAggregateRead),
            System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Static)!;
        Assert.Equal(
            System.ComponentModel.EditorBrowsableState.Never,
            beginWrite.GetCustomAttributes(
                    typeof(System.ComponentModel.EditorBrowsableAttribute),
                    inherit: false)
                .Cast<System.ComponentModel.EditorBrowsableAttribute>()
                .Single().State);
        Assert.Equal(
            System.ComponentModel.EditorBrowsableState.Never,
            beginRead.GetCustomAttributes(
                    typeof(System.ComponentModel.EditorBrowsableAttribute),
                    inherit: false)
                .Cast<System.ComponentModel.EditorBrowsableAttribute>()
                .Single().State);
        Assert.Equal(
            System.ComponentModel.EditorBrowsableState.Never,
            typeof(AcaciaScript.AggregateFieldWriter).GetCustomAttributes(
                    typeof(System.ComponentModel.EditorBrowsableAttribute),
                    inherit: false)
                .Cast<System.ComponentModel.EditorBrowsableAttribute>()
                .Single().State);
        Assert.Equal(
            System.ComponentModel.EditorBrowsableState.Never,
            typeof(AcaciaScript.AggregateFieldReader).GetCustomAttributes(
                    typeof(System.ComponentModel.EditorBrowsableAttribute),
                    inherit: false)
                .Cast<System.ComponentModel.EditorBrowsableAttribute>()
                .Single().State);
        Assert.DoesNotContain(
            typeof(ScriptReferenceRuntime).GetMethods(
                System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Static),
            method => method.Name.Contains("AggregateKey", StringComparison.Ordinal));

        AcaciaScript.AggregateFieldWriter writer = AcaciaScript.BeginAggregateWrite();
        writer.Write(0, -0.0f);
        writer.Write(0, float.NaN);
        writer.Write(13, "canonical");
        byte[] payload = writer.Finish();
        Assert.Equal(
            AggregateWireHarness.Encode(-0.0f, float.NaN, "canonical"),
            payload);

        AcaciaScript.AggregateFieldReader reader = AcaciaScript.BeginAggregateRead(payload);
        Assert.Equal(0.0f, reader.Read<float>(0));
        Assert.True(float.IsNaN(reader.Read<float>(0)));
        Assert.Equal("canonical", reader.Read<string>(13));
        reader.Finish();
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
    public void HashRoleReferenceCodec_RejectsDeadEncodeAndUnresolvedDecodeWithoutCollapsingIdentity()
    {
        Guid expected = Guid.Parse("00112233-4455-6677-8899-aabbccddeeff");
        var live = new object();
        ScriptCollectionCodec<object> codec = ScriptCollectionCodec<object>.CreateReference(
            18,
            id => id == expected ? live : null!,
            value => ReferenceEquals(value, live) ? expected : Guid.Empty,
            requireResolvedHashReferences: true);

        Assert.Same(live, codec.Decode(codec.Encode(live)));
        Assert.Throws<InvalidOperationException>(() => codec.Encode(new object()));
        Assert.Throws<InvalidOperationException>(() => codec.Decode(GuidBytes(Guid.NewGuid())));
        Assert.Null(codec.Decode(GuidBytes(Guid.Empty)));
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
    public void AggregateCodec_UsesGeneratedSelfDelimitedPayload()
    {
        static byte[] Encode(AggregateValue value)
        {
            byte[] payload = new byte[8];
            BinaryPrimitives.WriteInt32LittleEndian(payload, 4);
            BinaryPrimitives.WriteInt32LittleEndian(payload.AsSpan(4), value.Number);
            return payload;
        }

        static AggregateValue Decode(byte[] payload) =>
            new(BinaryPrimitives.ReadInt32LittleEndian(payload.AsSpan(4)));

        ScriptCollectionCodec<AggregateValue> codec =
            ScriptCollectionCodec<AggregateValue>.CreateAggregate(Encode, Decode);

        byte[] encoded = codec.Encode(new AggregateValue(42));
        Assert.Equal(19, codec.Tag);
        Assert.Equal(4, BinaryPrimitives.ReadInt32LittleEndian(encoded));
        Assert.Equal(new AggregateValue(42), codec.Decode(encoded));
    }

    [Fact]
    public void AggregateCodec_RejectsMalformedPayloadAndNonStructType()
    {
        ScriptCollectionCodec<AggregateValue> codec =
            ScriptCollectionCodec<AggregateValue>.CreateAggregate(
                _ => new byte[] { 8, 0, 0, 0, 1, 2, 3, 4 },
                _ => default);

        Assert.Throws<InvalidOperationException>(() => codec.Encode(default));
        Assert.Throws<InvalidOperationException>(() => codec.Decode(new byte[] { 1, 0, 0, 0 }));
        Assert.Throws<InvalidOperationException>(
            () => ScriptCollectionCodec<string>.CreateAggregate(_ => new byte[4], _ => string.Empty));
    }

    [Fact]
    public void AggregateHashRole_RejectsDeadAndUnresolvedNestedReferences()
    {
        static byte[] Encode(AggregateNodeValue value) => AggregateReferenceHarness.Encode(value.Value);
        static AggregateNodeValue Decode(byte[] payload) => new(AggregateReferenceHarness.Decode(payload));

        ScriptCollectionCodec<AggregateNodeValue> strict =
            ScriptCollectionCodec<AggregateNodeValue>.CreateAggregate(
                Encode,
                Decode,
                requireResolvedHashReferences: true);
        ScriptCollectionCodec<AggregateNodeValue> nonHash =
            ScriptCollectionCodec<AggregateNodeValue>.CreateAggregate(Encode, Decode);
        var dead = new Node(default);

        Assert.Throws<InvalidOperationException>(() => strict.Encode(new AggregateNodeValue(dead)));
        byte[] unresolved = AggregateReferenceHarness.Payload(Guid.NewGuid());
        Assert.Throws<InvalidOperationException>(() => strict.Decode(unresolved));
        Assert.Null(nonHash.Decode(unresolved).Value);
        Assert.Null(strict.Decode(AggregateReferenceHarness.Payload(Guid.Empty)).Value);
    }

    [Fact]
    public void AggregateComparer_UsesCanonicalSerializedBytesInsteadOfClrStructEquality()
    {
        static byte[] Encode(AggregateEqualityTrap value)
        {
            byte[] payload = new byte[8];
            BinaryPrimitives.WriteInt32LittleEndian(payload, 4);
            BinaryPrimitives.WriteInt32LittleEndian(payload.AsSpan(4), value.Serialized);
            return payload;
        }

        ScriptCollectionCodec<AggregateEqualityTrap> codec =
            ScriptCollectionCodec<AggregateEqualityTrap>.CreateAggregate(Encode, _ => default);
        IEqualityComparer<AggregateEqualityTrap> comparer = codec.Comparer;
        var sameWireLeft = new AggregateEqualityTrap(7, 1);
        var sameWireRight = new AggregateEqualityTrap(7, 2);
        var differentWire = new AggregateEqualityTrap(8, 1);

        Assert.False(EqualityComparer<AggregateEqualityTrap>.Default.Equals(sameWireLeft, sameWireRight));
        Assert.True(comparer.Equals(sameWireLeft, sameWireRight));
        Assert.Equal(comparer.GetHashCode(sameWireLeft), comparer.GetHashCode(sameWireRight));
        Assert.True(EqualityComparer<AggregateEqualityTrap>.Default.Equals(sameWireLeft, differentWire));
        Assert.False(comparer.Equals(sameWireLeft, differentWire));
    }

    [Fact]
    public void AggregateDictionaryFactory_SupportsDirectReferenceValueRoles()
    {
        Assert.NotNull(CreateDictionaryRoleCodec<AssetRef<NodeAsset>>(17));
        Assert.NotNull(CreateDictionaryRoleCodec<Node>(18));
        Assert.NotNull(CreateDictionaryRoleCodec<Component>(18));
    }

    [Fact]
    public void AggregateLiveViews_GuardTheScriptThreadBeforeEncoding()
    {
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                int encodeCalls = 0;
                static AggregateValue Decode(byte[] _) => default;
                byte[] Encode(AggregateValue value)
                {
                    encodeCalls++;
                    byte[] payload = new byte[8];
                    BinaryPrimitives.WriteInt32LittleEndian(payload, 4);
                    BinaryPrimitives.WriteInt32LittleEndian(payload.AsSpan(4), value.Number);
                    return payload;
                }

                var owner = new FakeCollectionScript();
                ScriptCollectionCodec<AggregateValue> aggregate =
                    ScriptCollectionCodec<AggregateValue>.CreateAggregate(Encode, Decode);
                var set = new AcaciaScriptHashSet<AggregateValue>(owner, 1, "Values", aggregate);
                var dictionary = new AcaciaScriptDictionary<int, AggregateValue>(
                    owner,
                    2,
                    "Lookup",
                    ScriptCollectionCodec<int>.CreateValue(1),
                    aggregate);

                Assert.Throws<EngineAccessException>(() => set.Add(new AggregateValue(1)));
                Assert.Throws<EngineAccessException>(
                    () => set.Comparer.Equals(new AggregateValue(1), new AggregateValue(1)));
                Assert.Throws<EngineAccessException>(() => dictionary.TryAdd(1, new AggregateValue(1)));
                Assert.Equal(0, encodeCalls);
            }
            catch (Exception exception)
            {
                failure = exception;
            }
        });
        thread.Start();
        thread.Join();
        if (failure != null)
            System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(failure).Throw();
    }

    [Fact]
    public void AggregateFieldWire_CanonicalizesFloatsAndRequiresExactConsumption()
    {
        float nonCanonicalNaN = BitConverter.Int32BitsToSingle(unchecked((int)0xffc01234));
        byte[] payload = AggregateWireHarness.Encode(-0f, nonCanonicalNaN, "héllo");

        Assert.Equal(payload.Length - 4, BinaryPrimitives.ReadInt32LittleEndian(payload));
        Assert.Equal(0, BinaryPrimitives.ReadInt32LittleEndian(payload.AsSpan(4)));
        Assert.Equal(
            unchecked((int)0x7fc00000),
            BinaryPrimitives.ReadInt32LittleEndian(payload.AsSpan(8)));

        (float zero, float nan, string text) = AggregateWireHarness.Decode(payload);
        Assert.Equal(0, BitConverter.SingleToInt32Bits(zero));
        Assert.True(float.IsNaN(nan));
        Assert.Equal("héllo", text);
        Assert.Throws<InvalidOperationException>(() => AggregateWireHarness.DecodeOnlyFirst(payload));
        Assert.Throws<InvalidOperationException>(
            () => AggregateWireHarness.Decode(new byte[] { 8, 0, 0, 0, 1, 2, 3, 4 }));

        byte[] negativeZero = new byte[17];
        BinaryPrimitives.WriteInt32LittleEndian(negativeZero, 13);
        BinaryPrimitives.WriteInt32LittleEndian(negativeZero.AsSpan(4), unchecked((int)0x80000000));
        BinaryPrimitives.WriteInt32LittleEndian(negativeZero.AsSpan(8), 0);
        BinaryPrimitives.WriteInt32LittleEndian(negativeZero.AsSpan(12), 1);
        negativeZero[16] = (byte)'x';
        Assert.Throws<InvalidOperationException>(() => AggregateWireHarness.Decode(negativeZero));

        byte[] invalidUtf8 = new byte[18];
        BinaryPrimitives.WriteInt32LittleEndian(invalidUtf8, 14);
        BinaryPrimitives.WriteInt32LittleEndian(invalidUtf8.AsSpan(4), 0);
        BinaryPrimitives.WriteInt32LittleEndian(invalidUtf8.AsSpan(8), 0);
        BinaryPrimitives.WriteInt32LittleEndian(invalidUtf8.AsSpan(12), 2);
        invalidUtf8[16] = 0xc3;
        invalidUtf8[17] = 0x28;
        Assert.Throws<InvalidOperationException>(() => AggregateWireHarness.Decode(invalidUtf8));

        byte[] invalidNullSentinel = new byte[16];
        BinaryPrimitives.WriteInt32LittleEndian(invalidNullSentinel, 12);
        BinaryPrimitives.WriteInt32LittleEndian(invalidNullSentinel.AsSpan(4), 0);
        BinaryPrimitives.WriteInt32LittleEndian(invalidNullSentinel.AsSpan(8), 0);
        BinaryPrimitives.WriteInt32LittleEndian(invalidNullSentinel.AsSpan(12), -2);
        Assert.Throws<InvalidOperationException>(() => AggregateWireHarness.Decode(invalidNullSentinel));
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

    private static object CreateDictionaryRoleCodec<T>(byte tag)
    {
        System.Reflection.MethodInfo factory = typeof(AcaciaScript)
            .GetMethod(
                "CreateCollectionRoleCodec",
                System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
            .MakeGenericMethod(typeof(T));
        return factory.Invoke(null, new object?[] { tag, null, null, false })!;
    }

    private static byte[] GuidBytes(Guid value)
        => ScriptCollectionCodec<Guid>.CreateReference(18, id => id, id => id).Encode(value);

}

internal abstract class AggregateReferenceHarness : AcaciaScript
{
    internal static byte[] Encode(Node? value)
    {
        AggregateFieldWriter writer = BeginAggregateWrite();
        writer.WriteNode(value);
        return writer.Finish();
    }

    internal static Node? Decode(byte[] payload)
    {
        AggregateFieldReader reader = BeginAggregateRead(payload);
        Node? value = reader.ReadNode<Node>();
        reader.Finish();
        return value;
    }

    internal static byte[] Payload(Guid value)
    {
        byte[] payload = new byte[20];
        BinaryPrimitives.WriteInt32LittleEndian(payload, 16);
        GuidBytes(value).CopyTo(payload, 4);
        return payload;
    }

    private static byte[] GuidBytes(Guid value)
        => ScriptCollectionCodec<Guid>.CreateReference(18, id => id, id => id).Encode(value);
}

internal abstract class AggregateWireHarness : AcaciaScript
{
    internal static byte[] Encode(float zero, float nan, string text)
    {
        AggregateFieldWriter writer = BeginAggregateWrite();
        writer.Write(0, zero);
        writer.Write(0, nan);
        writer.Write(13, text);
        return writer.Finish();
    }

    internal static (float Zero, float NaN, string Text) Decode(byte[] payload)
    {
        AggregateFieldReader reader = BeginAggregateRead(payload);
        float zero = reader.Read<float>(0);
        float nan = reader.Read<float>(0);
        string text = reader.Read<string>(13);
        reader.Finish();
        return (zero, nan, text);
    }

    internal static void DecodeOnlyFirst(byte[] payload)
    {
        AggregateFieldReader reader = BeginAggregateRead(payload);
        _ = reader.Read<float>(0);
        reader.Finish();
    }
}
