using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct AggregateStructRoot
{
    [SerializeField]
    private int _secret;
    public AggregateNestedValue Nested;
    public int[]? Samples;

    public readonly int Secret => _secret;

    public void SetSecret(int value)
    {
        _secret = value;
    }
}
