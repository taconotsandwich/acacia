using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateStructRootScript : AcaciaScript
{
    [NonSerialized]
    private AggregateStructRoot Settings;

    public AggregateStructRoot Snapshot() => Settings;

    public void Replace(AggregateStructRoot value) => Settings = value;

    public void Mutate(int value)
    {
        Settings.SetSecret(value);
        Settings.Nested.Number = value;
        Settings.Samples![0]++;
    }
}
