using Acacia.Engine.Persistence;
using Xunit;
using static Acacia.Engine.Persistence.PersistenceCodec;

namespace Acacia.Engine.Tests;

/// <summary>
/// Persistence field buffers shared with
/// <c>crates/acacia-storage/src/tests/field_codec/golden.rs</c>:
/// <c>fields.canonical.bin</c> (Rust-authored, canonical kinds only),
/// <c>fields.managed.bin</c> (authored here by the generated save codec, with
/// the narrow kinds), and <c>fields.managed.canonical.bin</c> (Rust's
/// re-encoding of the managed buffer).
/// </summary>
public partial class SerializationGoldenTests
{
    private static byte[] FieldMap(params (string Name, FieldPayload Payload)[] fields) =>
        EncodeFieldMap(fields.ToDictionary(field => field.Name, field => field.Payload, StringComparer.Ordinal));

    /// <summary>Mirrors <c>canonical_fields()</c> in Rust.</summary>
    private static byte[] CanonicalFields() => FieldMap(
        ("flag", EncodeBool(true)),
        ("count", EncodeInt64(-7)),
        ("big", EncodeInt64(long.MaxValue)),
        ("ratio", EncodeFloat64(0.25)),
        ("name", EncodeString("Aría 世界")),
        ("empty", EncodeString("")),
        ("items", EncodeArray(new[]
        {
            EncodeInt64(1),
            EncodeString("two"),
            EncodeBool(false),
            EncodeFloat64(-1.5),
            EncodeArray(Array.Empty<FieldPayload>()),
            EncodeObject(FieldMap(("x", EncodeInt64(3)))),
        })),
        ("stats", EncodeObject(FieldMap(
            ("health", EncodeInt64(80)),
            ("xp", EncodeFloat64(42.25)),
            ("inner", EncodeObject(FieldMap()))))));

    private static PinSaveData ManagedSave() => new()
    {
        Level = "café 世界",
        Lives = -3,
        Speed = 2.5f,
        Score = long.MaxValue,
        Ratio = 0.125,
        HardMode = true,
        Difficulty = PinDifficulty.Hard,
        Unlocked = new[] { 1, 3, 5 },
        Stats = new PinStats { Health = 80, Xp = 42.25 },
    };

    [Fact]
    public void Persistence_CanonicalFieldsEncodeToTheSharedFixture()
    {
        SerializationFixtures.AssertShared("persistence/fields.canonical.bin", CanonicalFields());
    }

    [Fact]
    public void Persistence_SharedFixtureDecodesToTheCanonicalFields()
    {
        Dictionary<string, FieldPayload> fields =
            DecodeFieldMap(SerializationFixtures.Read("persistence/fields.canonical.bin"));

        Assert.Equal(
            new[] { "big", "count", "empty", "flag", "items", "name", "ratio", "stats" },
            fields.Keys.Order(StringComparer.Ordinal));
        Assert.True(DecodeBool(fields["flag"]));
        Assert.Equal(-7, DecodeInt32(fields["count"]));
        Assert.Equal(long.MaxValue, DecodeInt64(fields["big"]));
        Assert.Equal(0.25, DecodeFloat64(fields["ratio"]));
        Assert.Equal("Aría 世界", DecodeString(fields["name"]));
        Assert.Equal("", DecodeString(fields["empty"]));

        List<FieldPayload> items = DecodeArray(fields["items"]);
        Assert.Equal(
            new[]
            {
                PersistenceFieldType.Int64, PersistenceFieldType.String, PersistenceFieldType.Bool,
                PersistenceFieldType.Float64, PersistenceFieldType.Array, PersistenceFieldType.Object,
            },
            items.Select(item => item.Type));
        Assert.Empty(DecodeArray(items[4]));
        Assert.Equal(3, DecodeInt64(DecodeFieldMap(DecodeObject(items[5]))["x"]));

        Dictionary<string, FieldPayload> stats = DecodeFieldMap(DecodeObject(fields["stats"]));
        Assert.Equal(80, DecodeInt64(stats["health"]));
        Assert.Equal(42.25, DecodeFloat64(stats["xp"]));
        Assert.Empty(DecodeFieldMap(DecodeObject(stats["inner"])));
    }

    [Fact]
    public void Persistence_GeneratedSaveCodecEncodesToItsFixture()
    {
        SaveSystem.Register<PinSaveData>();
        var codec = PersistenceRegistry.GetSave<PinSaveData>();

        byte[] fixture = SerializationFixtures.AssertBytes("persistence/fields.managed.bin", codec.Encode(ManagedSave()));

        // The generated codec writes the narrow kinds Rust widens on re-encode.
        Dictionary<string, FieldPayload> fields = DecodeFieldMap(fixture);
        Assert.Equal(
            new[] { "difficulty", "hard_mode", "level", "lives", "ratio", "score", "speed", "stats", "unlocked" },
            fields.Keys.Order(StringComparer.Ordinal));
        Assert.Equal(PersistenceFieldType.Int32, fields["lives"].Type);
        Assert.Equal(PersistenceFieldType.Float32, fields["speed"].Type);
        Assert.Equal(PersistenceFieldType.Enum, fields["difficulty"].Type);
        Assert.Equal(PersistenceFieldType.Object, fields["stats"].Type);
        Assert.All(DecodeArray(fields["unlocked"]), item => Assert.Equal(PersistenceFieldType.Int32, item.Type));
        AssertManagedSave(codec.Decode(fixture));
    }

    [Fact]
    public void Persistence_GeneratedSaveCodecDecodesTheRustCanonicalisedFixture()
    {
        SaveSystem.Register<PinSaveData>();
        var codec = PersistenceRegistry.GetSave<PinSaveData>();

        AssertManagedSave(codec.Decode(SerializationFixtures.Read("persistence/fields.managed.canonical.bin")));
    }

    private static void AssertManagedSave(PinSaveData decoded)
    {
        PinSaveData expected = ManagedSave();
        Assert.Equal(expected.Level, decoded.Level);
        Assert.Equal(expected.Lives, decoded.Lives);
        Assert.Equal(expected.Speed, decoded.Speed);
        Assert.Equal(expected.Score, decoded.Score);
        Assert.Equal(expected.Ratio, decoded.Ratio);
        Assert.Equal(expected.HardMode, decoded.HardMode);
        Assert.Equal(expected.Difficulty, decoded.Difficulty);
        Assert.Equal(expected.Unlocked, decoded.Unlocked);
        Assert.Equal(expected.Stats.Health, decoded.Stats.Health);
        Assert.Equal(expected.Stats.Xp, decoded.Stats.Xp);
    }

    internal enum PinDifficulty
    {
        Easy,
        Hard,
    }

    [Serializable]
    internal sealed class PinSaveData
    {
        public string Level { get; set; } = string.Empty;
        public int Lives { get; set; }
        public float Speed { get; set; }
        public long Score { get; set; }
        public double Ratio { get; set; }
        public bool HardMode { get; set; }
        public PinDifficulty Difficulty { get; set; }
        public int[] Unlocked { get; set; } = Array.Empty<int>();
        public PinStats Stats { get; set; } = new();
    }

    [Serializable]
    internal sealed class PinStats
    {
        public int Health { get; set; }
        public double Xp { get; set; }
    }
}
