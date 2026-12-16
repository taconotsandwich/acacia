#nullable enable

using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>The bytes a task configuration travels in, alone and inside the graph binary.</summary>
public class BehaviorTaskConfigTests
{
    private static readonly AssetId Asset = new(new Guid("00112233-4455-6677-8899-aabbccddeeff"));

    private static BehaviorTaskConfig EveryKind() =>
        BehaviorTaskConfig
            .Empty.With("Bool", BehaviorTaskValue.Bool(true))
            .With("Int", BehaviorTaskValue.Int(-7))
            .With("Float", BehaviorTaskValue.Float(1.5f))
            .With("String", BehaviorTaskValue.String("héllo"))
            .With("Enum", BehaviorTaskValue.Choice("Fast"))
            .With("Asset", BehaviorTaskValue.AssetRef(Asset))
            .With("Identifier", BehaviorTaskValue.Identifier(42));

    private static byte[] Field(string name, byte kind, params byte[] payload)
    {
        byte[] encoded = Encoding.UTF8.GetBytes(name);
        return BitConverter.GetBytes((uint)encoded.Length).Concat(encoded).Append(kind).Concat(payload).ToArray();
    }

    private static byte[] Encoded(params byte[][] fields) =>
        BitConverter.GetBytes((uint)fields.Length).Concat(fields.SelectMany(field => field)).ToArray();

    private static byte[] IntField(string name) => Field(name, 2, 1, 0, 0, 0);

    [Fact]
    public void EveryValueKind_SurvivesTheBytes()
    {
        BehaviorTaskConfig config = EveryKind();

        BehaviorTaskConfig read = BehaviorTaskConfig.FromBytes(config.ToBytes());

        Assert.Equal(config, read);
        Assert.Equal(config.Values, read.Values);
        Assert.True(read.TryGet("Asset", out BehaviorTaskValue asset));
        Assert.Equal(BehaviorTaskFieldKind.AssetRef, asset.Kind);
        Assert.Equal(Asset.Value, asset.AsAsset);
        Assert.True(read.TryGet("Float", out BehaviorTaskValue single));
        Assert.Equal(1.5f, single.AsFloat);
        Assert.True(read.TryGet("Int", out BehaviorTaskValue integer));
        Assert.Equal(-7, integer.AsInt);
        Assert.True(read.TryGet("String", out BehaviorTaskValue text));
        Assert.Equal("héllo", text.AsText);
        Assert.True(read.TryGet("Identifier", out BehaviorTaskValue identifier));
        Assert.Equal(42u, identifier.AsIdentifier);
        Assert.True(read.TryGet("Bool", out BehaviorTaskValue flag));
        Assert.True(flag.AsBool);
    }

    [Fact]
    public void TheEncoding_IsTheDocumentedLayout()
    {
        byte[] bytes = BehaviorTaskConfig.Empty.With("a", BehaviorTaskValue.Int(1)).ToBytes();

        Assert.Equal(new byte[] { 1, 0, 0, 0, 1, 0, 0, 0, (byte)'a', 2, 1, 0, 0, 0 }, bytes);
    }

    [Fact]
    public void AnAsset_IsWrittenAsBigEndianUuidBytes()
    {
        byte[] bytes = BehaviorTaskConfig.Empty.With("a", BehaviorTaskValue.AssetRef(Asset)).ToBytes();

        Assert.Equal(
            new byte[]
            {
                0x00,
                0x11,
                0x22,
                0x33,
                0x44,
                0x55,
                0x66,
                0x77,
                0x88,
                0x99,
                0xaa,
                0xbb,
                0xcc,
                0xdd,
                0xee,
                0xff,
            },
            bytes[^16..]
        );
    }

    [Fact]
    public void Fields_AreOrderedByUtf8Bytes_NotUtf16Units()
    {
        // The emoji encodes above U+FFFD in UTF-8 but below it in UTF-16, and Rust compares the former.
        BehaviorTaskValue value = BehaviorTaskValue.Bool(true);
        BehaviorTaskConfig config = BehaviorTaskConfig
            .Empty.With("\U0001F600", value)
            .With("�", value)
            .With("a", value)
            .With("Z", value);

        Assert.Equal(new[] { "Z", "a", "�", "\U0001F600" }, config.Values.Select(entry => entry.Key));
        Assert.Equal(config, BehaviorTaskConfig.FromBytes(config.ToBytes()));
    }

    [Fact]
    public void Configurations_WithTheSameValues_HaveTheSameBytesWhateverTheAuthoringOrder()
    {
        BehaviorTaskConfig first = BehaviorTaskConfig
            .Empty.With("a", BehaviorTaskValue.Int(1))
            .With("b", BehaviorTaskValue.Int(2));
        BehaviorTaskConfig second = BehaviorTaskConfig
            .Empty.With("b", BehaviorTaskValue.Int(2))
            .With("a", BehaviorTaskValue.Int(9))
            .With("a", BehaviorTaskValue.Int(1));

        Assert.Equal(first.ToBytes(), second.ToBytes());
        Assert.Equal(first, second);
        Assert.Equal(first.GetHashCode(), second.GetHashCode());
    }

    [Fact]
    public void AFloat_MustBeFinite()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => BehaviorTaskValue.Float(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => BehaviorTaskValue.Float(float.PositiveInfinity));
    }

    public static TheoryData<string, byte[]> MalformedConfigurations() =>
        new()
        {
            { "out of order", Encoded(IntField("b"), IntField("a")) },
            { "duplicate field", Encoded(IntField("a"), IntField("a")) },
            { "trailing bytes", Encoded(IntField("a")).Append((byte)0).ToArray() },
            { "unknown kind", Encoded(Field("a", 9, 0)) },
            { "kind zero", Encoded(Field("a", 0, 0)) },
            { "bad bool", Encoded(Field("a", 1, 2)) },
            { "not-a-number float", Encoded(Field("a", 3, BitConverter.GetBytes(float.NaN))) },
            { "infinite float", Encoded(Field("a", 3, BitConverter.GetBytes(float.PositiveInfinity))) },
            { "blank name", Encoded(IntField(" ")) },
            { "empty name", Encoded(IntField(string.Empty)) },
            { "blank enum member", Encoded(Field("a", 5, 1, 0, 0, 0, (byte)' ')) },
            { "truncated payload", Encoded(Field("a", 2, 1, 0)) },
            { "truncated asset", Encoded(Field("a", 6, 1, 2, 3)) },
            { "string longer than the data", Encoded(Field("a", 4, 100, 0, 0, 0, (byte)'x')) },
            { "invalid UTF-8 name", Encoded(new byte[] { 1, 0, 0, 0, 0xFF, 2, 1, 0, 0, 0 }) },
            { "field count beyond the data", new byte[] { 0xFF, 0xFF, 0xFF, 0xFF } },
            { "no field count", new byte[] { 1, 0 } },
        };

    [Theory]
    [MemberData(nameof(MalformedConfigurations))]
    public void MalformedBytes_AreRefused(string reason, byte[] bytes)
    {
        Assert.False(string.IsNullOrEmpty(reason));
        Assert.Throws<InvalidDataException>(() => BehaviorTaskConfig.FromBytes(bytes));
    }

    private static BehaviorGraphDescriptor ConfiguredGraph(BehaviorTaskConfig config)
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Sequence(Task("test.recording", config), Task("Plain")));
        return builder.Build();
    }

    [Fact]
    public void TheGraphBinary_CarriesConfigurationOnTaskNodesOnly()
    {
        BehaviorTaskConfig config = EveryKind();

        (BehaviorGraphDescriptor read, _, _) = BehaviorGraphBinary.Read(
            BehaviorGraphBinary.Write(ConfiguredGraph(config), targetBrain: null)
        );

        BtNode root = read.Regions.Single().Root!;
        Assert.Null(root.TaskConfig);
        Assert.Equal("test.recording", root.Children[0].LeafName);
        Assert.Equal(config, root.Children[0].TaskConfig);
        Assert.Null(root.Children[1].TaskConfig);
    }

    [Fact]
    public void AnEmptyConfiguration_StaysDistinctFromNone()
    {
        (BehaviorGraphDescriptor read, _, _) = BehaviorGraphBinary.Read(
            BehaviorGraphBinary.Write(ConfiguredGraph(BehaviorTaskConfig.Empty), targetBrain: null)
        );

        BtNode root = read.Regions.Single().Root!;
        Assert.Equal(BehaviorTaskConfig.Empty, root.Children[0].TaskConfig);
        Assert.Null(root.Children[1].TaskConfig);
    }

    [Fact]
    public void TheRuntimeBytes_KeepConfiguration()
    {
        BehaviorTaskConfig config = EveryKind();
        var asset = new BehaviorGraphAsset(ConfiguredGraph(config));

        BehaviorGraphAsset read = BehaviorGraphAsset.FromRuntimeBytes(asset.ToRuntimeBytes());

        Assert.Equal(config, read.Descriptor!.Regions.Single().Root!.Children[0].TaskConfig);
    }

    [Fact]
    public void AnUnsupportedFormatVersion_IsRefused()
    {
        byte[] bytes = BehaviorGraphBinary.Write(ConfiguredGraph(BehaviorTaskConfig.Empty), targetBrain: null);
        const ushort unsupported = BehaviorGraphBinary.BinaryVersion + 1;
        BinaryPrimitives.WriteUInt16LittleEndian(bytes.AsSpan(4), unsupported);

        InvalidDataException error = Assert.Throws<InvalidDataException>(() => BehaviorGraphBinary.Read(bytes));
        Assert.Contains(
            $"unsupported version {unsupported}; expected {BehaviorGraphBinary.BinaryVersion}.",
            error.Message,
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void AConfigurationLengthBeyondTheStream_IsRefusedBeforeAllocating()
    {
        BehaviorTaskConfig config = BehaviorTaskConfig.Empty.With("a", BehaviorTaskValue.Identifier(0xFEEDBEEF));
        byte[] bytes = BehaviorGraphBinary.Write(ConfiguredGraph(config), targetBrain: null);
        int payload = bytes.AsSpan().IndexOf(config.ToBytes());
        Assert.True(payload > 4);
        BitConverter.TryWriteBytes(bytes.AsSpan(payload - 4), int.MaxValue);

        Assert.Throws<InvalidDataException>(() => BehaviorGraphBinary.Read(bytes));
    }

    [Fact]
    public void Configuration_OnANodeThatIsNotATask_IsRefused()
    {
        Assert.Throws<ArgumentException>(() =>
            new BtNode(BtNodeKind.Run, leafName: "Region", taskConfig: BehaviorTaskConfig.Empty)
        );
    }

    [Fact]
    public void ATaskTypeUsedTwiceWithDifferentConfiguration_IsTwoRequirements()
    {
        var builder = new GraphBuilder();
        BehaviorTaskConfig slow = BehaviorTaskConfig.Empty.With("Limit", BehaviorTaskValue.Int(1));
        BehaviorTaskConfig fast = BehaviorTaskConfig.Empty.With("Limit", BehaviorTaskValue.Int(2));
        builder
            .Bt("Root", root: true)
            .Root(
                Sequence(
                    Task("test.recording", slow),
                    Task("test.recording", fast),
                    Task("test.recording", BehaviorTaskConfig.Empty.With("Limit", BehaviorTaskValue.Int(1)))
                )
            );

        IReadOnlyList<LeafRequirement> requirements = new BehaviorGraphAsset(builder.Build()).RequiredLeaves;

        Assert.Equal(
            new[]
            {
                new LeafRequirement("test.recording", LeafKind.Task, slow),
                new LeafRequirement("test.recording", LeafKind.Task, fast),
            },
            requirements
        );
    }
}
