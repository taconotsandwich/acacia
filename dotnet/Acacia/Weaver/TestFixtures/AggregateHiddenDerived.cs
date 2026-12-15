using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class AggregateHiddenDerived : AggregateHiddenBase
{
    public new int Value;
}
