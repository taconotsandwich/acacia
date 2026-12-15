using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateNestedGenericScript : AcaciaScript
{
    [NonSerialized]
    private AggregateGenericOuter<int>.Inner<string> Settings = new();

    public void Replace(int outer, string inner)
    {
        Settings.Set(outer, inner);
    }
}
