using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class PrivateCtorAggregateRootScript : AcaciaScript
{
    [NonSerialized]
    private PrivateCtorAggregateRoot Settings = PrivateCtorAggregateRoot.Create();

    public PrivateCtorAggregateRoot Snapshot() => Settings;

    public void ReplaceNull() => Settings = null!;
}
