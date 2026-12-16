using Acacia.Engine.Tests.Saves;

namespace Acacia.Engine.Tests;

// What an older build saved: `aTarget` comes before `quests`, so it holds the `$id`.
[Serializable]
public sealed class TargetSaveV1
{
    [Reference]
    public QuestState? aTarget;

    [Reference]
    public List<QuestState> quests = new();
}
