namespace Acacia.Engine.Tests;

[Serializable]
public sealed class TreeCollections
{
    public int[] scores = { 3, 1, 2 };
    public List<string?> names = new() { "b", "a" };
    public HashSet<string> tags = new(StringComparer.OrdinalIgnoreCase) { "zeta", "Alpha" };
    public HashSet<int> numbers = new() { 10, -2, 7 };
    public HashSet<TreeDamage> damages = new() { TreeDamage.Ice, TreeDamage.Blunt };
    public Dictionary<string, int> costs = new(StringComparer.OrdinalIgnoreCase) { ["$gold"] = 5, ["wood"] = 2 };
    public Dictionary<TreeDamage, float> resist = new() { [TreeDamage.Fire] = 0.5f };
    public Dictionary<int, string> slots = new() { [-1] = "off", [2] = "main" };
    public Dictionary<ulong, bool> flags = new() { [ulong.MaxValue] = true };
    public List<TreeAction> actions = new();
    public TreeAction?[] optional = Array.Empty<TreeAction?>();
    public Dictionary<string, TreeStats> stats = new();
    public List<int?> maybes = new();
}
