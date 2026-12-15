using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct AggregateNestedValue
{
    [SerializeField]
    private int _value;
    public int Number;

    public readonly int Value => _value;

    public void Set(int value)
    {
        _value = value;
    }

    public void Increment()
    {
        _value++;
    }
}
