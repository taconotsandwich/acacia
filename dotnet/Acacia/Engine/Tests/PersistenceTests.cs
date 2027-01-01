using System.IO.Hashing;
using System.Numerics;
using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Persistence;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

// Saves and options are stored as value trees: the bytes a slot holds are the TreeSerializer
// bytes of the save, read back in Strict mode.
public class PersistenceTests
{
    private const string PortraitId = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";

    [Fact]
    public void Save_RoundTripsAGraphThroughTheSlotBytes()
    {
        SaveSystem.Register<TestSave>();
        var dragon = new TestQuest { name = "dragon", stage = 2 };
        var save = new TestSave
        {
            level = "forest",
            stats = new TestStats { health = 80, xp = 42.25 },
            portrait = AssetRef<TextureAsset>.Parse(PortraitId),
        };
        save.flags["met_king"] = true;
        save.built.Add("mill");
        save.built.Add("forge");
        save.quests.Add(dragon);
        save.quests.Add(dragon);

        TestSave loaded = SaveSystem.Decode<TestSave>(SaveSystem.Encode(save, out _));

        Assert.Equal("forest", loaded.level);
        Assert.Equal((80, 42.25), (loaded.stats.health, loaded.stats.xp));
        Assert.Equal(new Dictionary<string, bool> { ["met_king"] = true }, loaded.flags);
        Assert.True(loaded.built.SetEquals(new[] { "mill", "forge" }));
        Assert.Equal(save.portrait, loaded.portrait);
        Assert.Equal(2, loaded.quests.Count);
        Assert.Same(loaded.quests[0], loaded.quests[1]);
        var quest = Assert.IsType<TestQuest>(loaded.quests[0]);
        Assert.Equal(("dragon", 2), (quest.name, quest.stage));
    }

    [Fact]
    public void Save_AnUnsetQuaternionLoadsAsIdentity()
    {
        SaveSystem.Register<TestSave>();

        TestSave loaded = SaveSystem.Decode<TestSave>(SaveSystem.Encode(new TestSave { level = "camp" }, out _));

        Assert.Equal(("camp", Quaternion.Identity), (loaded.level, loaded.facing));
    }

    [Fact]
    public void Save_AMissingKeyKeepsTheInitializer()
    {
        SaveSystem.Register<TestSave>();
        Dictionary<string, object> table = TreeSerializer.WriteTable(new TestSave { level = "cave" });
        table.Remove("stats");

        TestSave loaded = SaveSystem.Decode<TestSave>(BinaryValueWriter.EncodeTable(table));

        Assert.Equal("cave", loaded.level);
        Assert.Equal(100, loaded.stats.health);
    }

    [Fact]
    public void Save_AStoredUnknownKeyFailsWithItsPath()
    {
        SaveSystem.Register<TestSave>();
        Dictionary<string, object> table = TreeSerializer.WriteTable(new TestSave());
        ((Dictionary<string, object>)table["stats"])["mana"] = 5L;

        var refused = Assert.Throws<PersistenceException>(() =>
            SaveSystem.Decode<TestSave>(BinaryValueWriter.EncodeTable(table))
        );

        Assert.Equal(PersistenceError.Serialization, refused.Error);
        var error = Assert.IsType<TreeValueException>(refused.InnerException);
        Assert.Equal("stats.mana", error.Path);
        Assert.Equal("stats.mana: unknown key.", error.Message);
    }

    [Fact]
    public void Options_ResetFieldRestoresOnlyThatFieldsInitializer()
    {
        var options = new TestOptions { masterVolume = 0.25f, quality = "low" };

        Options.ResetField(options, "master_volume");

        Assert.Equal((1f, "low"), (options.masterVolume, options.quality));
        var error = Assert.Throws<PersistenceException>(() => Options.ResetField(options, "MasterVolume"));
        Assert.Equal(PersistenceError.InvalidArgument, error.Error);
    }

    [Fact]
    public void Options_ResetFieldReadsTheFieldAtTheCurrentVersion()
    {
        var options = new TestVersionedOptions { volume = 1, width = 9 };

        Options.ResetField(options, nameof(TestVersionedOptions.volume));

        Assert.Equal((5, 9, 2), (options.volume, options.width, options.upgradedFrom));
    }

    [Fact]
    public void Options_TypeId_IsTheXxh64OfTheCanonicalName()
    {
        const string canonicalName = "Acacia.Engine.Tests.PersistenceTests.TestOptions";
        ulong id = Options.TypeId<TestOptions>();
        var schema = Assert.Single(PersistenceRegistry.GetOptionsSchemas(), item => item.Name == canonicalName);

        Assert.Equal(XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(canonicalName)), id);
        Assert.Equal(id, schema.OptionsTypeId);
        Assert.Equal(
            new[]
            {
                new PersistenceFieldSchema("master_volume", "float"),
                new PersistenceFieldSchema("quality", "string"),
            },
            schema.Fields
        );
    }

    [Fact]
    public void SaveSystem_Rejects_Invalid_AutoSave_Config()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            SaveSystem.ConfigureAutoSave(
                new AutoSaveConfig<TestSave>
                {
                    Slot = "autosave",
                    IntervalSeconds = 0f,
                    DataFactory = static () => new TestSave(),
                }
            )
        );
        Assert.Throws<ArgumentNullException>(() =>
            SaveSystem.ConfigureAutoSave(new AutoSaveConfig<TestSave> { Slot = "autosave", DataFactory = null! })
        );
        Assert.Throws<ArgumentNullException>(() =>
            SaveSystem.ConfigureAutoSave(
                new AutoSaveConfig<TestSave> { Slot = null!, DataFactory = static () => new TestSave() }
            )
        );
        var refused = Assert.Throws<PersistenceException>(() =>
            SaveSystem.ConfigureAutoSave(
                new AutoSaveConfig<TestSave> { Slot = "Auto Save", DataFactory = static () => new TestSave() }
            )
        );
        Assert.Equal(PersistenceError.InvalidSlotName, refused.Error);
        SaveSystem.ConfigureAutoSave<TestSave>(null);
    }

    [Fact]
    public void SaveStorageStatus_IsUnavailableUntilItIsSet()
    {
        Assert.False(default(SaveStorageStatus).IsAvailable);
        Assert.Equal(string.Empty, default(SaveStorageStatus).Detail);
        Assert.True(SaveStorageStatus.Available().IsAvailable);
        Assert.Equal("full", SaveStorageStatus.Unavailable("full").Detail);
    }

    [Fact]
    public void Save_RecordsTheDataVersionItsTypeWrites()
    {
        SaveSystem.Register<TestSave>();
        SaveSystem.Register<TestVersionedSave>();

        _ = SaveSystem.Encode(new TestSave(), out int unversioned);
        _ = SaveSystem.Encode(new TestVersionedSave(), out int versioned);

        Assert.Equal((0, 3), (unversioned, versioned));
    }

    [Fact]
    public void SaveThumbnail_KeepsACopyOfExactlyItsPixels()
    {
        byte[] pixels = { 1, 2, 3, 4, 5, 6, 7, 8 };
        var thumbnail = new SaveThumbnail(2, 1, pixels);
        pixels[0] = 99;

        Assert.Equal((2, 1), (thumbnail.Width, thumbnail.Height));
        Assert.Equal(new byte[] { 1, 2, 3, 4, 5, 6, 7, 8 }, thumbnail.Pixels.ToArray());
        var error = Assert.Throws<ArgumentException>(() => new SaveThumbnail(1, 1, new byte[3]));
        Assert.StartsWith("A 1x1 save thumbnail holds 4 RGBA8 bytes, found 3.", error.Message);
        Assert.Throws<ArgumentOutOfRangeException>(() => new SaveThumbnail(0, 1, Array.Empty<byte>()));
        Assert.Throws<ArgumentOutOfRangeException>(() => new SaveThumbnail(1, -1, Array.Empty<byte>()));
        Assert.Throws<ArgumentNullException>(() => new SaveThumbnail(1, 1, null!));
    }

    [Fact]
    public void SaveThumbnail_FitAveragesEachBoxAndKeepsTheAspect()
    {
        // A 4x2 image: the left half 0 and 10, the right half 100 and 200, alpha 255.
        byte[] pixels = new byte[4 * 2 * 4];
        byte[] values = { 0, 10, 100, 200, 10, 0, 200, 100 };
        for (int i = 0; i < values.Length; i++)
        {
            pixels[(i * 4) + 0] = values[i];
            pixels[(i * 4) + 1] = values[i];
            pixels[(i * 4) + 2] = values[i];
            pixels[(i * 4) + 3] = 255;
        }

        SaveThumbnail fitted = SaveThumbnail.Fit(4, 2, pixels, 2, 2);

        Assert.Equal((2, 1), (fitted.Width, fitted.Height));
        // (0 + 10 + 10 + 0) / 4 = 5; (100 + 200 + 200 + 100) / 4 = 150.
        Assert.Equal(new byte[] { 5, 5, 5, 255, 150, 150, 150, 255 }, fitted.Pixels.ToArray());
    }

    [Fact]
    public void SaveThumbnail_FitKeepsAnImageThatAlreadyFitsAndRoundsTheMean()
    {
        byte[] small = { 1, 2, 3, 4 };
        SaveThumbnail kept = SaveThumbnail.Fit(1, 1, small, 8, 8);
        Assert.Equal((1, 1), (kept.Width, kept.Height));
        Assert.Equal(small, kept.Pixels.ToArray());

        // Two pixels 0 and 3 average to 1.5, which rounds half up to 2.
        byte[] pair = { 0, 0, 0, 0, 3, 3, 3, 3 };
        SaveThumbnail halved = SaveThumbnail.Fit(2, 1, pair, 1, 1);
        Assert.Equal(new byte[] { 2, 2, 2, 2 }, halved.Pixels.ToArray());

        Assert.Throws<ArgumentOutOfRangeException>(() => SaveThumbnail.Fit(1, 1, small, 0, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => SaveThumbnail.Fit(1, 1, small, 1, 0));
    }

    [Fact]
    public void SaveMetadata_StoresPlayTimeBesideTheCustomPairsAndNotTheThumbnail()
    {
        var metadata = new SaveMetadata
        {
            Custom = { ["chapter"] = "3" },
            PlaytimeSeconds = 12.5f,
            Thumbnail = new SaveThumbnail(1, 1, new byte[4]),
        };

        Assert.Equal(
            new Dictionary<string, string> { ["chapter"] = "3", ["playtime_seconds"] = "12.5" },
            metadata.ToNativeDictionary()
        );
    }

    [Serializable]
    internal sealed class TestSave
    {
        public string level = string.Empty;
        public TestStats stats = new();
        public Dictionary<string, bool> flags = new();
        public HashSet<string> built = new();
        public AssetRef<TextureAsset> portrait;
        public Quaternion facing;

        [Reference]
        public List<ITestQuest?> quests = new();
    }

    [Serializable, Version(3)]
    internal sealed class TestVersionedSave
    {
        public int score;
    }

    [Serializable]
    internal struct TestStats
    {
        public int health;
        public double xp;

        public TestStats()
        {
            health = 100;
            xp = 0;
        }
    }

    internal interface ITestQuest { }

    [Serializable]
    internal sealed class TestQuest : ITestQuest
    {
        public string name = string.Empty;
        public int stage;
    }

    [Serializable, Options]
    internal sealed class TestOptions
    {
        public float masterVolume = 1f;
        public string quality = "high";
    }

    [Serializable, Options, Version(2)]
    internal sealed class TestVersionedOptions : IUpgradable
    {
        public int volume = 5;
        public int width = 3;

        [NonSerialized]
        public int upgradedFrom;

        void IUpgradable.Upgrade(int fromVersion, StoredFields stored) => upgradedFrom = fromVersion;
    }
}
