using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateCollectionScript : AcaciaScript
{
    [NonSerialized]
    private AggregateValue[] Values = [];

    [NonSerialized]
    private List<AggregateValue> Items = [];

    [NonSerialized]
    private Dictionary<AggregateKey, int> ByKey = [];

    [NonSerialized]
    private Dictionary<int, AggregateValue> ByValue = [];

    [NonSerialized]
    private Dictionary<AggregateKey, Node> NodesByKey = [];

    [NonSerialized]
    private Dictionary<int, Node> NodesById = [];

    [NonSerialized]
    private HashSet<AggregateKey> Keys = [];

    public int Exercise(AggregateKey key, AggregateValue value)
    {
        Values[0] = value;
        Values[0].Increment();
        Items.Add(value);
        ByKey[key] = value.Count;
        ByValue[value.Count] = value;
        Keys.Add(key);
        return Values.Length + Items.Count + ByKey.Count + ByValue.Count + Keys.Count;
    }

    public void ExerciseMixed(AggregateKey key, Node node)
    {
        NodesByKey[key] = node;
        NodesById[key.Code] = node;
    }
}
