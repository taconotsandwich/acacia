using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateHiddenScript : AcaciaScript
{
    [NonSerialized]
    private AggregateHiddenDerived Settings = new();

    public int ReadValue() => Settings.Value;
}
