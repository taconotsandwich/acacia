namespace Acacia.Engine.Tests;

[Serializable]
public sealed class TreeHolder
{
    public TreeRange<int> span;
    public TreeRange<float> ratio;
    public TreeSecret secret = new();
    public TreeStats stats = new();
    public TreeHolder? child;
}
