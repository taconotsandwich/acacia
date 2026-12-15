using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateAliasMutationScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public void MutateLocalAlias(int value)
    {
        AggregateRoot snapshot = Settings;
        snapshot.Nested.Number = value;
    }
}
