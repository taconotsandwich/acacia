using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateByValueEscapeScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public void LoseRootMutation(int value)
    {
        MutateRoot(Settings, value);
    }

    public void LoseListMutation()
    {
        MutateList(Settings.Labels!);
    }

    private static void MutateRoot(AggregateRoot value, int number)
    {
        value.Nested.Number = number;
    }

    private static void MutateList(List<string> value)
    {
        value.Add("lost");
    }
}
