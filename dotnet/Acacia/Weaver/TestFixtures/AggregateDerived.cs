using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class AggregateDerived : AggregateBase<int>
{
    public int Own;
}
