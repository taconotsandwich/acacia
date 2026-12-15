using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateNonSerializedHiddenScript : AcaciaScript
{
    [NonSerialized]
    private AggregateNonSerializedHiddenDerived Settings = new();

    public int ReadValue() => Settings.Value;
}
