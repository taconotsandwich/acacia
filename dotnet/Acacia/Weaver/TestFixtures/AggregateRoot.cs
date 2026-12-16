using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public class AggregateRoot
{
    [SerializeField]
    private int _secret;
    public AggregateNestedValue Nested;
    public AggregateBox<int>? Box;
    public AggregateStructBox<int> StructBox;
    public int[]? Samples;
    public List<string>? Labels;
    public Dictionary<int, string>? Names;
    public HashSet<int>? Seen;

    public int Secret => _secret;

    public List<string>? ItemsView => Labels;

    public AggregateBox<int>? ChildView => Box;

    public IList<string> ItemsViewAsIList => Labels!;

    public ref int RefNumber => ref Nested.Number;

    public int MutatingSecret
    {
        get
        {
            _secret++;
            return _secret;
        }
    }

    public void SetSecret(int value)
    {
        _secret = value;
    }

    public List<string>? GetItems() => Labels;

    public AggregateBox<int>? GetChild() => Box;

    public object GetObject() => Labels!;

    public AggregateBoxViewBase GetBaseView() => new AggregateBoxView(Box!);

    public AggregateAliasWrapper GetWrapper() => new(Labels!);

    public AggregateAliasWrapper? GetNullableWrapper() => new AggregateAliasWrapper(Labels!);

    public AggregateAliasGenericWrapper<List<string>> GetGenericWrapper() => new(Labels!);

    public T GetGenericWrapper<T>()
        where T : struct => (T)(object)new AggregateAliasWrapper(Labels!);

    public T? GetNullableGenericWrapper<T>()
        where T : struct => (T)(object)new AggregateAliasWrapper(Labels!);

    public T Echo<T>(T value) => value;

    public T? EchoNullable<T>(T value)
        where T : struct => value;
}
