using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateSharedRootScriptB : AggregateSharedRootBaseScript
{
    [NonSerialized]
    private int Padding = 0;

    public int ReadPadding() => Padding;
}
