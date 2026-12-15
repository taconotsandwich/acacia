using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct AggregateWithNonSerializableNested
{
    public AggregateNonSerializableNested Nested;
}
