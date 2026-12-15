using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateSharedRootBaseScript : AcaciaScript
{
    [NonSerialized]
    protected AggregateSharedState Settings = new();

    public int ReadSharedValue() => Settings.Value;
}
