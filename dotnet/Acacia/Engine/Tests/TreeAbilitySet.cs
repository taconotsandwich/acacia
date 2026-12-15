namespace Acacia.Engine.Tests;

/// <summary>A set of <c>[Reference]</c> objects, after a list that may hold the same objects.</summary>
[Serializable]
public sealed class TreeAbilitySet
{
    [Reference]
    public List<ITreeAbility> owned = new();

    [Reference]
    public HashSet<ITreeAbility> set = new();
}
