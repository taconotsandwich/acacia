using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public struct AggregateAliasWrapper
{
    public List<string> Items;

    public AggregateAliasWrapper(List<string> items)
    {
        Items = items;
    }
}
