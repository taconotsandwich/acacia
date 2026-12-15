using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateIntermediateCollectionScript : AcaciaScript
{
    [NonSerialized]
    private List<AggregateWithNonSerializableNested> Values = [];
}
