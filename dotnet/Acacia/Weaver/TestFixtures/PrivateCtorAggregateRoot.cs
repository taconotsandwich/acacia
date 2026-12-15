using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class PrivateCtorAggregateRoot
{
    public int Value;

    [NonSerialized]
    public int Sentinel;

    private PrivateCtorAggregateRoot()
    {
        Sentinel = 73;
    }

    public static PrivateCtorAggregateRoot Create() => new();
}
