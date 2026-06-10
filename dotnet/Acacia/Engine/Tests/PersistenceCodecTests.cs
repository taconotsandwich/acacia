using Acacia.Engine.Persistence;
using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public class PersistenceCodecTests
{
    [Fact]
    public void Codec_RoundTrips_Primitives_NestedObjects_AndArrays()
    {
        var save = new TestSaveData
        {
            CurrentLevel = "forest",
            PlaytimeSeconds = 12.5f,
            HardMode = true,
            UnlockedAchievements = new[] { 1, 3, 5 },
            Stats = new TestStats
            {
                Health = 80,
                MaxHealth = 100,
                Xp = 42.25,
            },
        };

        SaveSystem.Register<TestSaveData>(1);
        var codec = PersistenceRegistry.GetSave<TestSaveData>();

        byte[] encoded = codec.Encode(save);
        var decoded = codec.Decode(encoded);
        var schema = Assert.Single(
            PersistenceRegistry.GetSaveSchemas(),
            item => item.Name.EndsWith(nameof(TestSaveData), StringComparison.Ordinal));

        Assert.Equal(save.CurrentLevel, decoded.CurrentLevel);
        Assert.Equal(save.PlaytimeSeconds, decoded.PlaytimeSeconds);
        Assert.Equal(save.HardMode, decoded.HardMode);
        Assert.Equal(save.UnlockedAchievements, decoded.UnlockedAchievements);
        Assert.Equal(save.Stats.Health, decoded.Stats.Health);
        Assert.Equal(save.Stats.MaxHealth, decoded.Stats.MaxHealth);
        Assert.Equal(save.Stats.Xp, decoded.Stats.Xp);
        Assert.Contains(schema.Fields, field => field.StorageName == "current_level");
        Assert.Contains(schema.Fields, field => field.StorageName == "stats");
    }

    [Fact]
    public void MigrationContext_Renames_Adds_AndTransforms_Fields()
    {
        var oldSave = new OldSaveData
        {
            LevelName = "forest",
            Score = 10,
        };

        SaveSystem.Register<OldSaveData>(1);
        SaveSystem.Register<NewSaveData>(1);
        var oldCodec = PersistenceRegistry.GetSave<OldSaveData>();
        var newCodec = PersistenceRegistry.GetSave<NewSaveData>();

        var context = new SaveMigrationContext(oldCodec.Encode(oldSave));
        context.RenameField(nameof(OldSaveData.LevelName), nameof(NewSaveData.CurrentLevel));
        context.TransformInt(nameof(OldSaveData.Score), value => value * 2);
        context.AddField(nameof(NewSaveData.HardMode), false);

        var migrated = newCodec.Decode(context.ToBytes());

        Assert.Equal("forest", migrated.CurrentLevel);
        Assert.Equal(20, migrated.Score);
        Assert.False(migrated.HardMode);
    }

    [Fact]
    public void Codec_Rejects_Mismatched_Field_Type()
    {
        var field = new PersistenceCodec.FieldPayload(
            PersistenceCodec.PersistenceFieldType.String,
            System.Text.Encoding.UTF8.GetBytes("not-an-int"));

        Assert.Throws<InvalidDataException>(() =>
            PersistenceCodec.DecodeInt32(field));
    }

    [Fact]
    public void Decoders_Accept_Widened_Storage_Kinds()
    {
        // The on-disk form is TOML, which has only 64-bit integers / floats and no enum type, so
        // narrow fields round-trip back tagged with the wider storage kind. The decoders must
        // narrow them rather than reject them (regression: int/float/enum saves were unreadable).
        var widenedInt = new PersistenceCodec.FieldPayload(
            PersistenceCodec.PersistenceFieldType.Int64,
            BitConverter.GetBytes(1337L));
        Assert.Equal(1337, PersistenceCodec.DecodeInt32(widenedInt));

        var widenedFloat = new PersistenceCodec.FieldPayload(
            PersistenceCodec.PersistenceFieldType.Float64,
            BitConverter.GetBytes((double)7.5f));
        Assert.Equal(7.5f, PersistenceCodec.DecodeFloat32(widenedFloat));

        var widenedEnum = new PersistenceCodec.FieldPayload(
            PersistenceCodec.PersistenceFieldType.String,
            System.Text.Encoding.UTF8.GetBytes("Forest"));
        Assert.Equal("Forest", PersistenceCodec.DecodeEnum(widenedEnum));

        // A widened Int64 that does not fit in Int32 is still rejected.
        var overflow = new PersistenceCodec.FieldPayload(
            PersistenceCodec.PersistenceFieldType.Int64,
            BitConverter.GetBytes((long)int.MaxValue + 1));
        Assert.Throws<InvalidDataException>(() => PersistenceCodec.DecodeInt32(overflow));
    }

    [Fact]
    public void Codec_Survives_Storage_Canonicalization_Of_A_Full_Save()
    {
        // Mirror what the native toml bridge does on read-back: an encoded save goes to TOML and
        // comes back with every Int32 widened to Int64, every Float32 to Float64, and every enum
        // to a plain string -- recursively through arrays and nested objects. The generated
        // Decode<T> must reconstruct the original DTO from that canonicalized form.
        var save = new TestSaveData
        {
            CurrentLevel = "forest",
            PlaytimeSeconds = 12.5f,
            HardMode = true,
            UnlockedAchievements = new[] { 1, 3, 5 },
            Stats = new TestStats { Health = 80, MaxHealth = 100, Xp = 42.25 },
        };

        SaveSystem.Register<TestSaveData>(1);
        var codec = PersistenceRegistry.GetSave<TestSaveData>();

        byte[] storageForm = SimulateStorageCanonicalization(codec.Encode(save));
        var decoded = codec.Decode(storageForm);

        Assert.Equal(save.CurrentLevel, decoded.CurrentLevel);
        Assert.Equal(save.PlaytimeSeconds, decoded.PlaytimeSeconds);
        Assert.Equal(save.HardMode, decoded.HardMode);
        Assert.Equal(save.UnlockedAchievements, decoded.UnlockedAchievements);
        Assert.Equal(save.Stats.Health, decoded.Stats.Health);
        Assert.Equal(save.Stats.MaxHealth, decoded.Stats.MaxHealth);
        Assert.Equal(save.Stats.Xp, decoded.Stats.Xp);
    }

    // Re-encode a field map the way the native TOML bridge does: TOML widens Int32->Int64 and
    // Float32->Float64 and has no enum type (enums become strings). Recurses into arrays/objects.
    private static byte[] SimulateStorageCanonicalization(byte[] encoded)
    {
        var map = PersistenceCodec.DecodeFieldMap(encoded);
        var widened = new Dictionary<string, PersistenceCodec.FieldPayload>(map.Count);
        foreach (var pair in map)
            widened[pair.Key] = WidenField(pair.Value);
        return PersistenceCodec.EncodeFieldMap(widened);
    }

    private static PersistenceCodec.FieldPayload WidenField(PersistenceCodec.FieldPayload field)
    {
        switch (field.Type)
        {
            case PersistenceCodec.PersistenceFieldType.Int32:
                return PersistenceCodec.EncodeInt64(BitConverter.ToInt32(field.Payload));
            case PersistenceCodec.PersistenceFieldType.Float32:
                return PersistenceCodec.EncodeFloat64(BitConverter.ToSingle(field.Payload));
            case PersistenceCodec.PersistenceFieldType.Enum:
                return new PersistenceCodec.FieldPayload(
                    PersistenceCodec.PersistenceFieldType.String, field.Payload);
            case PersistenceCodec.PersistenceFieldType.Array:
                var items = PersistenceCodec.DecodeArray(field);
                var widenedItems = new List<PersistenceCodec.FieldPayload>(items.Count);
                foreach (var item in items)
                    widenedItems.Add(WidenField(item));
                return PersistenceCodec.EncodeArray(widenedItems);
            case PersistenceCodec.PersistenceFieldType.Object:
                return PersistenceCodec.EncodeObject(
                    SimulateStorageCanonicalization(PersistenceCodec.DecodeObject(field)));
            default:
                return field;
        }
    }

    [Fact]
    public void Codec_Rejects_Invalid_Bool_And_Field_Map_Shapes()
    {
        var invalidBool = new PersistenceCodec.FieldPayload(
            PersistenceCodec.PersistenceFieldType.Bool,
            new byte[] { 2 });

        Assert.Throws<InvalidDataException>(() => PersistenceCodec.DecodeBool(invalidBool));
        Assert.Throws<ArgumentException>(() => PersistenceCodec.StorageName(" "));

        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, System.Text.Encoding.UTF8, leaveOpen: true);
        byte[] name = System.Text.Encoding.UTF8.GetBytes("flag");
        writer.Write(2u);
        for (int i = 0; i < 2; i++)
        {
            writer.Write((ushort)name.Length);
            writer.Write(name);
            writer.Write((byte)PersistenceCodec.PersistenceFieldType.Bool);
            writer.Write(1u);
            writer.Write((byte)i);
        }
        writer.Flush();

        Assert.Throws<InvalidDataException>(() => PersistenceCodec.DecodeFieldMap(stream.ToArray()));
    }

    [Fact]
    public void Codec_Rejects_Invalid_Utf8_Text()
    {
        byte[] invalidUtf8 = { 0xC3, 0x28 };
        var field = new PersistenceCodec.FieldPayload(
            PersistenceCodec.PersistenceFieldType.String,
            invalidUtf8);

        Assert.Throws<DecoderFallbackException>(() => PersistenceCodec.DecodeString(field));
        Assert.Throws<EncoderFallbackException>(() => PersistenceCodec.EncodeEnum("\uD800"));
    }

    [Fact]
    public void Codec_Rejects_Truncated_String_Payload()
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, System.Text.Encoding.UTF8, leaveOpen: true);
        byte[] name = System.Text.Encoding.UTF8.GetBytes("name");
        byte[] payload = System.Text.Encoding.UTF8.GetBytes("abc");
        writer.Write(1u);
        writer.Write((ushort)name.Length);
        writer.Write(name);
        writer.Write((byte)PersistenceCodec.PersistenceFieldType.String);
        writer.Write(checked((uint)payload.Length + 4u));
        writer.Write(payload);
        writer.Flush();

        SaveSystem.Register<StringSaveData>(1);
        var codec = PersistenceRegistry.GetSave<StringSaveData>();

        Assert.Throws<InvalidDataException>(() => codec.Decode(stream.ToArray()));
    }

    [Fact]
    public void Options_TypeId_Is_Stable_For_Type()
    {
        uint first = Options.TypeId<TestOptions>();
        uint second = Options.TypeId<TestOptions>();
        var schema = Assert.Single(
            PersistenceRegistry.GetOptionsSchemas(),
            item => item.Name.EndsWith(nameof(TestOptions), StringComparison.Ordinal));

        Assert.NotEqual(0u, first);
        Assert.Equal(first, second);
        Assert.Equal(first, schema.OptionsTypeId);
        Assert.Contains(schema.Fields, field => field.StorageName == "master_volume");
    }

    [Fact]
    public void SaveSystem_Rejects_Invalid_AutoSave_Config()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            SaveSystem.ConfigureAutoSave(new AutoSaveConfig<TestSaveData> { IntervalSeconds = 0f }));
        Assert.Throws<ArgumentNullException>(() =>
            SaveSystem.ConfigureAutoSave(new AutoSaveConfig<TestSaveData> { IntervalSeconds = 1f }));
        SaveSystem.ConfigureAutoSave<TestSaveData>(null);
    }

    [Fact]
    public void SaveSystem_Rejects_Invalid_Migration_Registration()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            SaveSystem.Register<TestSaveData>(0));

        Assert.Throws<ArgumentException>(() =>
            SaveSystem.Register<NewSaveData>(
                currentSchemaVersion: 3,
                migrations: new SaveMigration[] { new SkippingMigration() }));
    }

    internal sealed class TestSaveData
    {
        public string CurrentLevel { get; set; } = string.Empty;
        public float PlaytimeSeconds { get; set; }
        public bool HardMode { get; set; }
        public int[] UnlockedAchievements { get; set; } = Array.Empty<int>();
        public TestStats Stats { get; set; } = new();
    }

    [Serializable]
    internal sealed class TestStats
    {
        public int Health { get; set; }
        public int MaxHealth { get; set; }
        public double Xp { get; set; }
    }

    internal sealed class OldSaveData
    {
        public string LevelName { get; set; } = string.Empty;
        public int Score { get; set; }
    }

    internal sealed class NewSaveData
    {
        public string CurrentLevel { get; set; } = string.Empty;
        public int Score { get; set; }
        public bool HardMode { get; set; }
    }

    internal sealed class StringSaveData
    {
        public string Name { get; set; } = string.Empty;
    }

    internal sealed class SkippingMigration : SaveMigration
    {
        public override int FromVersion => 1;
        public override int ToVersion => 3;
        public override void Migrate(SaveMigrationContext context) { }
    }

    [Options]
    internal sealed class TestOptions
    {
        public float MasterVolume { get; set; } = 1f;
    }
}
