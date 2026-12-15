using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateBranchMutationScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public void Mutate(bool first)
    {
        Settings.Nested.Number = first ? 1 : 2;
    }
}
