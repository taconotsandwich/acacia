using Acacia.Engine.Tests.Saves;

namespace Acacia.Engine.Tests;

// `pinned`, `recent` and `spare` dropped; Upgrade reads them, `recent` first.
[Serializable, Version(2)]
public sealed class PinnedSave : IUpgradable
{
    [Reference]
    public List<QuestState> quests = new();

    [NonSerialized]
    public QuestState? recent;

    [NonSerialized]
    public QuestState? pinned;

    [NonSerialized]
    public QuestState? spare;

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
        stored.TryGet("recent", out recent);
        stored.TryGet("pinned", out pinned);
        stored.TryGet("spare", out spare);
    }
}
