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
