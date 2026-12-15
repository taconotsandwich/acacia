using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct ReferenceAggregateCollections
{
    public int Count;

    public ReferenceHolder Fixed;

    public ReferenceHolder[]? Array;

    public List<ReferenceHolder>? List;

    public Dictionary<string, ReferenceHolder>? Dictionary;

    public HashSet<ReferenceHolder>? Set;
}
