using System.Buffers.Binary;
using System.Numerics;
using System.Text;
using Acacia.Engine.Persistence;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

// Saves and options as stored bytes. This suite writes the value trees under persistence/;
// crates/acacia-storage/src/tests/{saves,options}/golden.rs reads them, stores them in the
// slot and options files under storage/, and this suite reads those files back.
public partial class SerializationGoldenTests
{
    private const string GoldenPortraitId = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";

    [Fact]
    public void PersistenceSave_MatchesTheFixture()
    {
        SaveSystem.Register<GoldenSave>();

        byte[] fixture = SerializationFixtures.AssertBytes("persistence/save.aval", SaveSystem.Encode(GoldenSave.Sample()));

        Dictionary<string, object> table = BinaryValueReader.DecodeTable(fixture);
        Assert.Equal(Items(0.0, 0.0, 0.0, 1.0), table["facing"]);
        Assert.Equal(Items("forge", "mill"), table["built"]);
        Assert.Equal(GoldenPortraitId, table["portrait"]);
        Assert.Equal(
            Items(
                Table(("$id", 1L), ("$type", "Acacia.Engine.Tests.GoldenQuest"), ("name", "dragon"), ("stage", 2L)),
                TreeRef(1)),
            table["quests"]);
        GoldenSave copy = SaveSystem.Decode<GoldenSave>(fixture);
        Assert.Same(copy.quests[0], copy.quests[1]);
        AssertRewritesTo(fixture, copy);
    }

    [Fact]
    public void PersistenceOptions_MatchTheFixture()
    {
        byte[] fixture = SerializationFixtures.AssertBytes(
            "persistence/options.aval",
            TreeSerializer.Write(new GoldenOptions { masterVolume = 0.5f, quality = "ultra" }));

        Assert.Equal(Table(("masterVolume", 0.5), ("quality", "ultra")), BinaryValueReader.DecodeTable(fixture));
        AssertRewritesTo(fixture, TreeSerializer.Read<GoldenOptions>(fixture, TreeLoadMode.Strict));
    }

    [Fact]
    public void StorageSave_HoldsTheSaveTree()
    {
        SaveSystem.Register<GoldenSave>();
        (long timestamp, Dictionary<string, string> metadata, byte[] payload) = SlotFile("storage/save.acsv");

        Assert.Equal(1_700_000_000L, timestamp);
        Assert.Equal(new Dictionary<string, string> { ["chapter"] = "2", ["character"] = "Aría" }, metadata);
        Assert.Equal(Convert.ToHexString(SerializationFixtures.Read("persistence/save.aval")), Convert.ToHexString(payload));
        GoldenSave save = SaveSystem.Decode<GoldenSave>(payload);
        Assert.Equal(("forest", Quaternion.Identity), (save.level, save.facing));
        Assert.Same(save.quests[0], save.quests[1]);
    }

    [Fact]
    public void StorageOptions_HoldTheOptionsTreeUnderItsTypeId()
    {
        var file = new StoredBytes(SerializationFixtures.Read("storage/options.acop"));

        // Magic, format, then entries of u64 type id, timestamp and payload.
        Assert.Equal("ACOP", file.Ascii(4));
        Assert.Equal(1u, file.U32());
        var entries = new Dictionary<ulong, byte[]>();
        for (uint index = file.U32(); index > 0; index--)
        {
            ulong typeId = file.U64();
            file.I64();
            entries.Add(typeId, file.Bytes(file.U32()));
        }
        file.End();

        byte[] payload = entries[Options.TypeId<GoldenOptions>()];
        Assert.Equal(Convert.ToHexString(SerializationFixtures.Read("persistence/options.aval")), Convert.ToHexString(payload));
        GoldenOptions options = TreeSerializer.Read<GoldenOptions>(payload, TreeLoadMode.Strict);
        Assert.Equal((0.5f, "ultra"), (options.masterVolume, options.quality));
    }

    /// <summary>The timestamp, metadata and payload of the save slot file at <paramref name="relativePath"/>.</summary>
    private static (long Timestamp, Dictionary<string, string> Metadata, byte[] Payload) SlotFile(string relativePath)
    {
        var slot = new StoredBytes(SerializationFixtures.Read(relativePath));

        // Magic, format, schema, timestamp, metadata pairs, then the payload.
        Assert.Equal("ACSV", slot.Ascii(4));
        Assert.Equal(1u, slot.U32());
        Assert.Equal((uint)SaveSystem.SaveSchema, slot.U32());
        long timestamp = slot.I64();
        var metadata = new Dictionary<string, string>();
        for (uint index = slot.U32(); index > 0; index--)
            metadata.Add(slot.Str32(), slot.Str32());
        byte[] payload = slot.Bytes(slot.U32());
        slot.End();
        return (timestamp, metadata, payload);
    }

    private sealed class StoredBytes(byte[] bytes)
    {
        private int _offset;

        public string Ascii(int length) => Encoding.ASCII.GetString(Bytes((uint)length));

        public uint U32() => BinaryPrimitives.ReadUInt32LittleEndian(Bytes(4));

        public ulong U64() => BinaryPrimitives.ReadUInt64LittleEndian(Bytes(8));

        public long I64() => BinaryPrimitives.ReadInt64LittleEndian(Bytes(8));

        public string Str32() => Encoding.UTF8.GetString(Bytes(U32()));

        public byte[] Bytes(uint length)
        {
            byte[] slice = bytes.AsSpan(_offset, checked((int)length)).ToArray();
            _offset += slice.Length;
            return slice;
        }

        public void End() => Assert.Equal(bytes.Length, _offset);
    }
}

[Serializable]
internal sealed class GoldenSave
{
    public string level = string.Empty;
    public GoldenStats stats = new();
    public Dictionary<string, bool> flags = new();
    public HashSet<string> built = new();
    public AssetRef<TextureAsset> portrait;
    public Quaternion facing;
    [Reference] public List<IGoldenQuest?> quests = new();

    internal static GoldenSave Sample()
    {
        var dragon = new GoldenQuest { name = "dragon", stage = 2 };
        var save = new GoldenSave
        {
            level = "forest",
            stats = new GoldenStats { health = 80, xp = 42.25 },
            portrait = AssetRef<TextureAsset>.Parse("6f9619ff-8b86-d011-b42d-00cf4fc964ff"),
        };
        save.flags["met_king"] = true;
        save.flags["saw_ending"] = false;
        save.built.Add("mill");
        save.built.Add("forge");
        save.quests.Add(dragon);
        save.quests.Add(dragon);
        return save;
    }
}

[Serializable]
internal struct GoldenStats
{
    public int health;
    public double xp;
}

internal interface IGoldenQuest
{
}

[Serializable]
internal sealed class GoldenQuest : IGoldenQuest
{
    public string name = string.Empty;
    public int stage;
}

[Serializable, Options]
internal sealed class GoldenOptions
{
    public float masterVolume = 1f;
    public string quality = "high";
}
