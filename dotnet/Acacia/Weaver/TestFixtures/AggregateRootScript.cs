using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateRootScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public AggregateRoot Snapshot() => Settings;

    public AggregateRoot LocalSnapshot()
    {
        AggregateRoot snapshot = Settings;
        return snapshot;
    }

    public bool HasSettings() => Settings is not null;

    public void Replace(AggregateRoot value) => Settings = value;

    public void ReplaceNull() => Settings = null!;

    public void ReplaceSubtype() => Settings = new AggregateRootSubtype();

    public int ReadMutatingGetter() => Settings.MutatingSecret;

    public int ReadGenericScalar() => Settings.Echo(7);

    public int ReadNullableGenericScalar() => Settings.EchoNullable(7) ?? 0;

    public void CopyModifyWriteback(int value)
    {
        AggregateRoot snapshot = Settings;
        snapshot.Nested.Number = value;
        Settings = snapshot;
    }

    public void DeepStore(int value)
    {
        Settings.Nested.Number = value;
        Settings.Nested.Set(value);
        Settings.Box!.Set(value + 1);
    }

    public void Compound()
    {
        Settings.Nested.Number += 2;
        Settings.Nested.Increment();
    }

    public void MutateCollections()
    {
        Settings.Samples![0] += 1;
        Settings.Labels!.Add("next");
        Settings.Names![1] = "one";
        Settings.Seen!.Add(1);
    }

}
