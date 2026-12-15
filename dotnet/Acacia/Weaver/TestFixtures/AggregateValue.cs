using System.Numerics;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct AggregateValue
{
    public int Count;
    public string? Name;
    public Vector2 Point;

    public void Increment()
    {
        Count++;
    }
}
