namespace Acacia.Engine.Tests.Saves;

[Serializable]
public abstract class QuestState
{
    public int stage;

    [Reference]
    public QuestState? unlocks;
}
