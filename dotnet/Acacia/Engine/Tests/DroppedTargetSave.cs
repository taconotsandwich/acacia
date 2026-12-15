using Acacia.Engine.Tests.Saves;

namespace Acacia.Engine.Tests;

// `aTarget` dropped: its table is a key this version does not know.
[Serializable, Version(2)]
public sealed class DroppedTargetSave : IUpgradable
{
    [Reference] public List<QuestState> quests = new();

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
    }
}
