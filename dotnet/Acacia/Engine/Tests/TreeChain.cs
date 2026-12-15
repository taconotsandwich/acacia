namespace Acacia.Engine.Tests;

[Serializable]
public sealed class TreeChain : ITreeAbility
{
    public string label = "";

    [Reference]
    public ITreeAbility? next;
}
