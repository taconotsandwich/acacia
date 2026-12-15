using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public struct AggregateAliasGenericWrapper<T>
{
    public T Value;

    public AggregateAliasGenericWrapper(T value)
    {
        Value = value;
    }
}
