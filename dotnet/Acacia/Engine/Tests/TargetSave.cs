using Acacia.Engine.Tests.Saves;

namespace Acacia.Engine.Tests;

// `aTarget` renamed `zTarget`, which now reads after `quests`.
[Serializable]
public sealed class TargetSave
{
    [Reference]
    public List<QuestState> quests = new();

    [FormerlyNamed("aTarget"), Reference]
    public QuestState? zTarget;
}
