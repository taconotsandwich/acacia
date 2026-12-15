using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateInheritedRootScript : AcaciaScript
{
    [NonSerialized]
    private AggregateDerived Settings = new();

    public int SnapshotBase() => Settings.BaseValue;

    public int SnapshotOwn() => Settings.Own;

    public void MutateOwn(int value) => Settings.Own = value;
}
