namespace Acacia.Engine.Tests;

/// <summary>Stores its items as one packed string and rebuilds them on load.</summary>
[Serializable]
public sealed class TreeInventory : ISerializationCallbacks
{
    public string packed = "";
    public TreeTally tally;

    [NonSerialized]
    public List<string> items = new();

    [NonSerialized]
    public List<string> calls = new();

    void ISerializationCallbacks.OnBeforeSave()
    {
        packed = string.Join(",", items);
        calls.Add("save");
    }

    void ISerializationCallbacks.OnAfterLoad()
    {
        calls.Add("load " + packed + " " + tally.count);
        items = packed.Split(',').ToList();
    }
}
