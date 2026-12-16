using Acacia.Engine.Tests.Saves;

namespace Acacia.Engine.Tests;

// What an older build saved: `pinned` holds the `$id`, `recent` a `$ref` to it.
[Serializable]
public sealed class PinnedSaveV1
{
    [Reference]
    public QuestState? pinned;

    [Reference]
    public List<QuestState> quests = new();

    [Reference]
    public QuestState? recent;

    [Reference]
    public QuestState? spare;
}
