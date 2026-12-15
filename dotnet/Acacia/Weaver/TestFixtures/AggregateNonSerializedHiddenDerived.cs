using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class AggregateNonSerializedHiddenDerived : AggregateHiddenBase
{
    [NonSerialized]
    private new int Value = 0;

    public int ReadHiddenValue() => Value;
}
