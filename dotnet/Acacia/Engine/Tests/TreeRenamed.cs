namespace Acacia.Engine.Tests;

[Serializable]
public sealed class TreeRenamed
{
    [FormerlyNamed("gold", "money")]
    public int coins;
    public TreeWeather weather;
    public Dictionary<TreeWeather, int> days = new();
    public HashSet<TreeWeather> seen = new();

    [Reference]
    public ITreeSpell? spell;

    [Reference]
    public ITreeCharm<int>? charm;
}
