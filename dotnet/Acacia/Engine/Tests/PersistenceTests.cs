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

        TestSave loaded = SaveSystem.Decode<TestSave>(SaveSystem.Encode(save));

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

        TestSave loaded = SaveSystem.Decode<TestSave>(SaveSystem.Encode(new TestSave { level = "camp" }));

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

        var error = Assert.Throws<TreeValueException>(() =>
            SaveSystem.Decode<TestSave>(BinaryValueWriter.EncodeTable(table))
        );

        Assert.Equal("stats.mana", error.Path);
        Assert.Equal("stats.mana: unknown key.", error.Message);
    }

    [Fact]
    public void Options_ResetFieldRestoresOnlyThatFieldsInitializer()
    {
        var options = new TestOptions { masterVolume = 0.25f, quality = "low" };

        Options.ResetField(options, "master_volume");

        Assert.Equal((1f, "low"), (options.masterVolume, options.quality));
        Assert.Throws<MissingMemberException>(() => Options.ResetField(options, "MasterVolume"));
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
            SaveSystem.ConfigureAutoSave(new AutoSaveConfig<TestSave> { IntervalSeconds = 0f })
        );
        Assert.Throws<ArgumentNullException>(() =>
            SaveSystem.ConfigureAutoSave(new AutoSaveConfig<TestSave> { IntervalSeconds = 1f })
        );
        SaveSystem.ConfigureAutoSave<TestSave>(null);
    }

    [Fact]
    public void SaveSystem_Accepts_Only_Current_Schema()
    {
        SaveSystem.RequireSaveSchema(SaveSystem.SaveSchema);
        const int unsupported = SaveSystem.SaveSchema + 1;
        var error = Assert.Throws<InvalidOperationException>(() => SaveSystem.RequireSaveSchema(unsupported));
        Assert.Equal($"Save data: unsupported version {unsupported}; expected {SaveSystem.SaveSchema}.", error.Message);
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
