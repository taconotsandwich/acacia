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
