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
        byte[] written = SaveSystem.Encode(OldSave());

        TargetSave save = SaveSystem.Decode<TargetSave>(written);

        SlayQuest wolf = Assert.IsType<SlayQuest>(save.zTarget);
        Assert.Equal(("wolf", 2), (wolf.target, wolf.stage));
        Assert.Same(wolf, save.quests[0]);
        Assert.Same(wolf, Assert.IsType<DeliverQuest>(save.quests[1]).unlocks);
    }

    [Fact]
    public void Strict_ADroppedFieldThatHeldTheFirstOccurrenceKeepsOneInstance()
    {
        byte[] written = SaveSystem.Encode(OldSave());

        DroppedTargetSave save = SaveSystem.Decode<DroppedTargetSave>(written);

        SlayQuest wolf = Assert.IsType<SlayQuest>(save.quests[0]);
        Assert.Equal(("wolf", 2), (wolf.target, wolf.stage));
        Assert.Same(wolf, Assert.IsType<DeliverQuest>(save.quests[1]).unlocks);
    }

    [Fact]
    public void Upgrade_ReadsRemovedFieldsAsTheInstanceTheSaveShares()
    {
        var wolf = new SlayQuest { target = "wolf" };
        byte[] written = SaveSystem.Encode(new PinnedSaveV1
        {
            pinned = wolf,
            quests = { wolf },
            recent = wolf,
            spare = new DeliverQuest { item = "pelt" },
        });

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
        byte[] written = SaveSystem.Encode(new PinnedSaveV1 { pinned = wolf, recent = wolf });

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
            quests = { wolf, new DeliverQuest { item = "pelt", unlocks = wolf } },
        };
    }
}

// What an older build saved: `aTarget` comes before `quests`, so it holds the `$id`.
[Serializable]
public sealed class TargetSaveV1
{
    [Reference] public QuestState? aTarget;
    [Reference] public List<QuestState> quests = new();
}

// `aTarget` renamed `zTarget`, which now reads after `quests`.
[Serializable]
public sealed class TargetSave
{
    [Reference] public List<QuestState> quests = new();
    [FormerlyNamed("aTarget"), Reference] public QuestState? zTarget;
}

// `aTarget` dropped: its table is a key this version does not know.
[Serializable, Version(2)]
public sealed class DroppedTargetSave : IUpgradable
{
    [Reference] public List<QuestState> quests = new();

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
    }
}

// What an older build saved: `pinned` holds the `$id`, `recent` a `$ref` to it.
[Serializable]
public sealed class PinnedSaveV1
{
    [Reference] public QuestState? pinned;
    [Reference] public List<QuestState> quests = new();
    [Reference] public QuestState? recent;
    [Reference] public QuestState? spare;
}

// `pinned`, `recent` and `spare` dropped; Upgrade reads them, `recent` first.
[Serializable, Version(2)]
public sealed class PinnedSave : IUpgradable
{
    [Reference] public List<QuestState> quests = new();
    [NonSerialized] public QuestState? recent;
    [NonSerialized] public QuestState? pinned;
    [NonSerialized] public QuestState? spare;

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
        stored.TryGet("recent", out recent);
        stored.TryGet("pinned", out pinned);
        stored.TryGet("spare", out spare);
    }
}
