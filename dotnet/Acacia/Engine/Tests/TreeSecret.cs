namespace Acacia.Engine.Tests;

[Serializable]
public sealed class TreeSecret
{
    [SerializeField]
    private int hidden = 3;

    [SerializeField]
    internal string note = "n";

    public int Hidden
    {
        get => hidden;
        set => hidden = value;
    }
}
