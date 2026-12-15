using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateCtorScript : AcaciaScript
{
    [NonSerialized]
    private AggregateCtorState Top = new();

    [NonSerialized]
    private AggregateCtorContainer Root = new();

    [NonSerialized]
    private List<AggregateCtorState> Items = [];

    public int ReadSentinels() => Top.Sentinel + Root.Nested.Sentinel + Items[0].Sentinel;
}
