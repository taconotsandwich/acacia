using System.Numerics;
using Acacia.Engine.Persistence;
using Acacia.Engine.Serialization;
using Acacia.Engine.Tests.Saves;
using Xunit;

namespace Acacia.Engine.Tests;

// The plan's MasterSave end to end. This suite writes the tree a version-1 build saved under
// persistence/master_save_v1.aval; crates/acacia-storage/src/tests/saves/golden.rs stores it
// in the slot file storage/master_save_v1.acsv; this suite reads it out of that slot,
// upgrades it to version 2, writes it back and reads that again.
public partial class SerializationGoldenTests
{
    private const int LegacyMasterSaveVersion = 1;
    private const string HelmId = "1f2e3d4c-5b6a-4978-8a9b-0c1d2e3f4a5b";
    private const string SwordId = "9a8b7c6d-5e4f-4321-9fed-cba987654321";

    [Fact]
    public void MasterSaveV1_MatchesTheFixture()
    {
        SerializationFixtures.AssertBytes(
            "persistence/master_save_v1.aval",
            BinaryValueWriter.EncodeTable(MasterSaveTree(LegacyMasterSaveVersion))
        );
    }

    [Fact]
    public void MasterSave_UpgradesAVersionOneSlotAndRoundTrips()
    {
        SaveSystem.Register<MasterSave>();
        SlotFileParts slot = SlotFile("storage/master_save_v1.acsv");
        byte[] payload = slot.Payload;
        Assert.Equal((1_690_000_000L, "1"), (slot.Timestamp, slot.Metadata["chapter"]));
        Assert.Equal((LegacyMasterSaveVersion, null), (slot.DataVersion, slot.Thumbnail));
        Assert.Equal(
            Convert.ToHexString(SerializationFixtures.Read("persistence/master_save_v1.aval")),
            Convert.ToHexString(payload)
        );

        MasterSave upgraded = SaveSystem.Decode<MasterSave>(payload);

        AssertMasterSave(upgraded);
        Assert.Equal(new[] { $"upgrade from {LegacyMasterSaveVersion}", "after load" }, upgraded.hooks);

        byte[] written = SaveSystem.Encode(upgraded, out int dataVersion);
        Assert.Equal(MasterSaveTree(2), BinaryValueReader.DecodeTable(written));
        Assert.Equal(2, dataVersion);

        MasterSave reread = SaveSystem.Decode<MasterSave>(written);

        AssertMasterSave(reread);
        Assert.Equal(new[] { "upgrade from 2", "after load" }, reread.hooks);
        AssertRewritesTo(written, reread);
    }

    private static void AssertMasterSave(MasterSave save)
    {
        Assert.Equal(120, save.coins);
        Assert.Equal(
            new Dictionary<string, bool>
            {
                ["found_map"] = true,
                ["met_king"] = true,
                ["saw_ending"] = true,
            },
            save.storyFlags
        );
        Assert.Equal(new HashSet<string> { "forge", "mill" }, save.builtHouses);
        Assert.Equal(
            new Dictionary<EquipmentSlotType, AssetRef<EquipmentData>>
            {
                [EquipmentSlotType.Head] = AssetRef<EquipmentData>.Parse(HelmId),
                [EquipmentSlotType.Weapon] = AssetRef<EquipmentData>.Parse(SwordId),
            },
            save.equipped
        );
        Assert.Equal((6, 18), (save.spawnWindows["forest"].min, save.spawnWindows["forest"].max));
        Assert.Equal(new Vector3(1.5f, 0f, -3f), save.playerPosition);

        Assert.Equal(2, save.quests.Count);
        var slay = Assert.IsType<SlayQuest>(save.quests[0]);
        var deliver = Assert.IsType<DeliverQuest>(save.quests[1]);
        Assert.Equal(("wolf", 2, "pelt", 0), (slay.target, slay.stage, deliver.item, deliver.stage));
        Assert.Same(deliver, slay.unlocks);
        Assert.Same(slay, deliver.unlocks);
    }

    /// <summary>
    /// The save tree at <paramref name="version"/>: version 1 as the older build wrote it, with
    /// <c>gold</c>, <c>legacyFlags</c>, the <c>Hand</c> slot and <c>HuntQuest</c>; version 2
    /// as this build writes the upgraded save.
    /// </summary>
    private static Dictionary<string, object> MasterSaveTree(int version)
    {
        bool old = version == LegacyMasterSaveVersion;
        Dictionary<string, object> tree = Table(
            ("$version", (long)version),
            ("built_houses", Items("forge", "mill")),
            ("equipped", Table(("Head", HelmId), (old ? "Hand" : "Weapon", SwordId))),
            ("player_position", Items(1.5, 0.0, -3.0)),
            (
                "quests",
                Items(
                    Table(
                        ("$id", 1L),
                        ("$type", old ? "Acacia.Engine.Tests.Saves.HuntQuest" : "Acacia.Engine.Tests.Saves.SlayQuest"),
                        ("stage", 2L),
                        ("target", "wolf"),
                        (
                            "unlocks",
                            Table(
                                ("$id", 2L),
                                ("$type", "Acacia.Engine.Tests.Saves.DeliverQuest"),
                                ("item", "pelt"),
                                ("stage", 0L),
                                ("unlocks", TreeRef(1))
                            )
                        )
                    ),
                    TreeRef(2)
                )
            ),
            ("spawn_windows", Table(("forest", Table(("max", 18L), ("min", 6L)))))
        );
        if (old)
        {
            tree.Add("gold", 120L);
            tree.Add("legacyFlags", Items("met_king", "saw_ending"));
            tree.Add("story_flags", Table(("found_map", true)));
        }
        else
        {
            tree.Add("coins", 120L);
            tree.Add("story_flags", Table(("found_map", true), ("met_king", true), ("saw_ending", true)));
        }
        return tree;
    }
}
