namespace Acacia.Engine.Tests;

/// <summary>Links to other abilities through a set, so two links may hold each other.</summary>
[Serializable]
public sealed class TreeLink : ITreeAbility
{
    public string label = "";

    [Reference]
    public HashSet<ITreeAbility> links = new();
}
