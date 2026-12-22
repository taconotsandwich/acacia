using Acacia.Engine.Persistence;
using Acacia.Engine.Tests.Saves;
using Xunit;

namespace Acacia.Engine.Tests;

// A save written by an older build gives `$id` to the first occurrence in that build's field
// order. A rename or a dropped field can put a `$ref` ahead of its `$id` for the build that
// reads it, so a strict read resolves a `$ref` against the whole tree.
public class SaveReferenceOrderTests
{
    public SaveReferenceOrderTests()
    {
        SaveSystem.Register<TargetSaveV1>();
        SaveSystem.Register<TargetSave>();
        SaveSystem.Register<DroppedTargetSave>();
        SaveSystem.Register<PinnedSaveV1>();
        SaveSystem.Register<PinnedSave>();
    }

    [Fact]
    public void Strict_ARenameThatMovesTheFirstOccurrenceLaterKeepsOneInstance()
    {
        byte[] written = SaveSystem.Encode(OldSave(), out _);

        TargetSave save = SaveSystem.Decode<TargetSave>(written);

        SlayQuest wolf = Assert.IsType<SlayQuest>(save.zTarget);
        Assert.Equal(("wolf", 2), (wolf.target, wolf.stage));
        Assert.Same(wolf, save.quests[0]);
        Assert.Same(wolf, Assert.IsType<DeliverQuest>(save.quests[1]).unlocks);
    }

    [Fact]
    public void Strict_ADroppedFieldThatHeldTheFirstOccurrenceKeepsOneInstance()
    {
        byte[] written = SaveSystem.Encode(OldSave(), out _);

        DroppedTargetSave save = SaveSystem.Decode<DroppedTargetSave>(written);

        SlayQuest wolf = Assert.IsType<SlayQuest>(save.quests[0]);
        Assert.Equal(("wolf", 2), (wolf.target, wolf.stage));
        Assert.Same(wolf, Assert.IsType<DeliverQuest>(save.quests[1]).unlocks);
    }

    [Fact]
    public void Upgrade_ReadsRemovedFieldsAsTheInstanceTheSaveShares()
    {
        var wolf = new SlayQuest { target = "wolf" };
        byte[] written = SaveSystem.Encode(
            new PinnedSaveV1
            {
                pinned = wolf,
                quests = { wolf },
                recent = wolf,
                spare = new DeliverQuest { item = "pelt" },
            },
            out _
        );

        PinnedSave save = SaveSystem.Decode<PinnedSave>(written);

        Assert.Equal("wolf", Assert.IsType<SlayQuest>(save.quests[0]).target);
        Assert.Same(save.quests[0], save.recent);
        Assert.Same(save.quests[0], save.pinned);
        Assert.Equal("pelt", Assert.IsType<DeliverQuest>(save.spare).item);
    }

    [Fact]
    public void Upgrade_ReadsARemovedRefWhoseFirstOccurrenceIsNotReadYet()
    {
        var wolf = new SlayQuest { target = "wolf" };
        byte[] written = SaveSystem.Encode(new PinnedSaveV1 { pinned = wolf, recent = wolf }, out _);

        PinnedSave save = SaveSystem.Decode<PinnedSave>(written);

        Assert.Equal("wolf", Assert.IsType<SlayQuest>(save.recent).target);
        Assert.Same(save.recent, save.pinned);
    }

    private static TargetSaveV1 OldSave()
    {
        var wolf = new SlayQuest { target = "wolf", stage = 2 };
        return new TargetSaveV1
        {
            aTarget = wolf,
            quests =
            {
                wolf,
                new DeliverQuest { item = "pelt", unlocks = wolf },
            },
        };
    }
}
