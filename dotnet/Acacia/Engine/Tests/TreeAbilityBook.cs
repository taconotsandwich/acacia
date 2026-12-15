namespace Acacia.Engine.Tests;

[Serializable]
public sealed class TreeAbilityBook
{
    [Reference]
    public ITreeAbility? first;

    [Reference]
    public ITreeAbility? second;

    [Reference]
    public List<ITreeAbility?> all = new();

    [Reference]
    public Dictionary<string, ITreeAbility?> named = new();
}
