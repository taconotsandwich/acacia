namespace Acacia.Engine.Tests.Saves;

[Serializable, FormerlyNamed("Acacia.Engine.Tests.Saves.HuntQuest")]
public sealed class SlayQuest : QuestState
{
    public string target = "";
}
