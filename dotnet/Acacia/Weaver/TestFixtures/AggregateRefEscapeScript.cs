using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateRefEscapeScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public ref int Escape() => ref Settings.Nested.Number;
}
