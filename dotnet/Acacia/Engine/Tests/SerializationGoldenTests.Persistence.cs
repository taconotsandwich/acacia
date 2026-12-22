using System.Numerics;
using Acacia.Engine.CompilerServices;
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

        byte[] fixture = SerializationFixtures.AssertBytes(
            "persistence/save.aval",
            SaveSystem.Encode(GoldenSave.Sample(), out _)
        );

        Dictionary<string, object> table = BinaryValueReader.DecodeTable(fixture);
        Assert.Equal(Items(0.0, 0.0, 0.0, 1.0), table["facing"]);
        Assert.Equal(Items("forge", "mill"), table["built"]);
        Assert.Equal(GoldenPortraitId, table["portrait"]);
        Assert.Equal(
            Items(
                Table(("$id", 1L), ("$type", "Acacia.Engine.Tests.GoldenQuest"), ("name", "dragon"), ("stage", 2L)),
                TreeRef(1)
            ),
            table["quests"]
        );
        GoldenSave copy = SaveSystem.Decode<GoldenSave>(fixture);
        Assert.Same(copy.quests[0], copy.quests[1]);
        AssertRewritesTo(fixture, copy);
    }

    [Fact]
    public void PersistenceOptions_MatchTheFixture()
    {
        byte[] fixture = SerializationFixtures.AssertBytes(
            "persistence/options.aval",
            TreeSerializer.Write(new GoldenOptions { masterVolume = 0.5f, quality = "ultra" })
        );

        Assert.Equal(Table(("master_volume", 0.5), ("quality", "ultra")), BinaryValueReader.DecodeTable(fixture));
        AssertRewritesTo(fixture, TreeSerializer.Read<GoldenOptions>(fixture, TreeLoadMode.Strict));
    }

    [Fact]
    public void StorageSave_HoldsTheSaveTree()
    {
        SaveSystem.Register<GoldenSave>();
        SlotFileParts slot = SlotFile("storage/save.acsv");
        byte[] payload = slot.Payload;

        Assert.Equal((0, 1_700_000_000L), (slot.DataVersion, slot.Timestamp));
        Assert.Equal(new Dictionary<string, string> { ["chapter"] = "2", ["character"] = "Aría" }, slot.Metadata);
        Assert.Equal((2, 1), (slot.Thumbnail?.Width, slot.Thumbnail?.Height));
        Assert.Equal(new byte[] { 255, 0, 0, 255, 0, 128, 255, 64 }, slot.Thumbnail?.Pixels.ToArray());
        Assert.Equal(
            Convert.ToHexString(SerializationFixtures.Read("persistence/save.aval")),
            Convert.ToHexString(payload)
        );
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
        _ = file.U32();
        var entries = new Dictionary<ulong, byte[]>();
        for (uint index = file.U32(); index > 0; index--)
        {
            ulong typeId = file.U64();
            file.I64();
            entries.Add(typeId, file.Bytes(file.U32()));
        }
        file.End();

        byte[] payload = entries[Options.TypeId<GoldenOptions>()];
        Assert.Equal(
            Convert.ToHexString(SerializationFixtures.Read("persistence/options.aval")),
            Convert.ToHexString(payload)
        );
        GoldenOptions options = TreeSerializer.Read<GoldenOptions>(payload, TreeLoadMode.Strict);
        Assert.Equal((0.5f, "ultra"), (options.masterVolume, options.quality));
    }
}
