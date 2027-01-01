using Acacia.Engine;

namespace ScriptTestAssembly;

[Serializable]
public class AggregateBaseSettings
{
    [SerializeField] private int _baseValue = 2;

    public int BaseValue => _baseValue;

    public void AddBase(int delta)
    {
        _baseValue += delta;
    }
}

[Serializable]
public struct AggregateNestedState
{
    public int Counter;

    public void Increment()
    {
        Counter++;
    }
}

[Serializable]
public sealed class AggregateChildSettings
{
    public int Value = 8;

    public void Add(int delta)
    {
        Value += delta;
    }
}

[Serializable]
public struct AggregateClosedBox<T>
{
    public T Value;
}

[Serializable]
public class AggregateSettings : AggregateBaseSettings
{
    public int Other = 3;
    public AggregateNestedState Nested = new() { Counter = 9 };
    public AggregateChildSettings? Child = new();
    public AggregateClosedBox<int> Box = new() { Value = 14 };
    public int[]? Numbers = [4, 5];
    public List<int>? Items = [6];
    public Dictionary<int, string>? Lookup = new() { [1] = "one" };
    public HashSet<int>? Seen = [7];
}

[Serializable]
public sealed class AggregateSettingsSubtype : AggregateSettings
{
    public int Extra = 100;
}

[Serializable]
public sealed class AggregatePrivateDefaults
{
    [NonSerialized] private int _sentinel = 41;
    [SerializeField] private int _value = 12;

    internal AggregatePrivateDefaults()
    {
    }

    public int Sentinel => _sentinel;
    public int Value => _value;
}

[Serializable]
public struct AggregateStructRoot
{
    public int Counter;
    public AggregateNestedState Nested;
}

[Serializable]
public struct AggregatePair
{
    public int Number;
    public string? Label;
    public Node? Target;
    [SerializeField] private int _hidden;

    public AggregatePair(int number, string label, Node? target, int hidden)
    {
        Number = number;
        Label = label;
        Target = target;
        _hidden = hidden;
    }

    public readonly int Hidden => _hidden;

    public void Increment()
    {
        Number++;
    }
}

public partial class AggregateLifecycleScript : AcaciaScript, IAwake, IStart, IUpdate
{
    public AggregateSettings Settings = new();
    public AggregateStructRoot StructState = new()
    {
        Counter = 20,
        Nested = new AggregateNestedState { Counter = 30 },
    };
    public AggregatePrivateDefaults? Optional;
    public AggregatePair[] PairArray =
    [
        new AggregatePair { Number = 1, Label = "array" },
    ];
    public List<AggregatePair> PairList =
    [
        new AggregatePair { Number = 2, Label = "list" },
    ];
    public Dictionary<AggregatePair, AggregatePair> PairMap = new()
    {
        [new AggregatePair { Number = 3, Label = "key" }] =
            new AggregatePair { Number = 4, Label = "value" },
    };
    public HashSet<AggregatePair> PairSet =
    [
        new AggregatePair { Number = 5, Label = "set" },
    ];

    internal static ulong ObservationFlags { get; private set; }

    public void Awake()
    {
        if (PairArray.Length == 0 || PairArray[0].Target?.NodeId != Node.NodeId)
            return;

        bool mapKey = false;
        bool mapValue = false;
        foreach ((AggregatePair key, AggregatePair value) in PairMap)
        {
            mapKey |= key.Target?.NodeId == Node.NodeId;
            mapValue |= value.Target?.NodeId == Node.NodeId;
        }
        bool list = PairList.Any(value => value.Target?.NodeId == Node.NodeId);
        bool set = PairSet.Any(value => value.Target?.NodeId == Node.NodeId);
        if (list && mapKey && mapValue && set)
            SetFlag(21);
    }

    public void Start()
    {
        AggregateSettings snapshot = Settings;
        if (snapshot.BaseValue == 7 && snapshot.Other == 99 && snapshot.Nested.Counter == 13 &&
            snapshot.Child?.Value == 10 && snapshot.Box.Value == 15)
        {
            SetFlag(14);
            if (snapshot.Numbers is [5, 5] && snapshot.Items is [6, 10] &&
                snapshot.Lookup?.GetValueOrDefault(2) == "two" && snapshot.Seen?.Contains(11) == true)
            {
                SetFlag(15);
            }
            if (Optional!.Sentinel == 41 && Optional.Value == 12)
                SetFlag(16);
            if (StructState.Counter == 21 && StructState.Nested.Counter == 31)
                SetFlag(17);
            if (PairArray[0].Number == 13 && PairArray[0].Hidden == 2 &&
                PairList.Any(value => value.Number == 22 && value.Hidden == 3))
            {
                SetFlag(18);
            }
            if (PairMap.Any(pair =>
                    pair.Key.Number == 32 && pair.Key.Hidden == 4 &&
                    pair.Value.Number == 42 && pair.Value.Hidden == 5) &&
                PairSet.Any(value => value.Number == 52 && value.Hidden == 6))
            {
                SetFlag(19);
            }
            if (PairArray[0].Target?.NodeId == Node.NodeId &&
                PairList.Any(value => value.Target?.NodeId == Node.NodeId) &&
                PairMap.Any(pair =>
                    pair.Key.Target?.NodeId == Node.NodeId && pair.Value.Target?.NodeId == Node.NodeId) &&
                PairSet.Any(value => value.Target?.NodeId == Node.NodeId))
            {
                SetFlag(20);
            }
            return;
        }

        if (snapshot.BaseValue == 2 && snapshot.Other == 3 && snapshot.Nested.Counter == 9 &&
            snapshot.Child?.Value == 8 && snapshot.Box.Value == 14)
        {
            SetFlag(0);
        }
        if (snapshot.Numbers is [4, 5] && snapshot.Items is [6] &&
            snapshot.Lookup?.GetValueOrDefault(1) == "one" && snapshot.Seen?.Contains(7) == true)
        {
            SetFlag(1);
        }

        AggregatePrivateDefaults optional = Optional!;
        if (optional.Sentinel == 41 && optional.Value == 12)
            SetFlag(2);
        Optional = null!;
        optional = Optional!;
        if (optional.Sentinel == 41 && optional.Value == 12)
            SetFlag(3);

        if (StructState.Counter == 20 && StructState.Nested.Counter == 30)
            SetFlag(4);
        if (PairArray[0].Number == 1 && PairList[0].Number == 2 &&
            PairMap.Count == 1 && PairSet.Count == 1)
        {
            SetFlag(5);
        }

        Settings.AddBase(5);
        Settings.Nested.Increment();
        Settings.Child!.Add(2);
        Settings.Box.Value++;
        Settings.Numbers![0]++;
        Settings.Items!.Add(10);
        Settings.Lookup![2] = "two";
        Settings.Seen!.Add(11);
        Settings.Nested.Counter += ReentrantDelta();

        StructState.Counter++;
        StructState.Nested.Increment();

        PairArray[0] = new AggregatePair(12, "array-mutated", Node, 2);
        PairArray[0].Increment();
        PairList.Add(new AggregatePair(22, "list-mutated", Node, 3));
        PairMap[new AggregatePair(32, "map-key", Node, 4)] =
            new AggregatePair(42, "map-value", Node, 5);
        PairSet.Add(new AggregatePair(52, "set-mutated", Node, 6));
    }

    public void Update()
    {
        AggregateSettings snapshot = Settings;
        if (snapshot.BaseValue == 7 && snapshot.Other == 99 && snapshot.Nested.Counter == 13 &&
            snapshot.Child?.Value == 10 && snapshot.Box.Value == 15)
        {
            SetFlag(6);
        }
        if (snapshot.Numbers is [5, 5] && snapshot.Items is [6, 10] &&
            snapshot.Lookup?.GetValueOrDefault(2) == "two" && snapshot.Seen?.Contains(11) == true)
        {
            SetFlag(7);
        }
        if (StructState.Counter == 21 && StructState.Nested.Counter == 31)
            SetFlag(8);
        if (PairArray[0].Number == 13 && PairArray[0].Hidden == 2 &&
            PairArray[0].Target?.NodeId == Node.NodeId)
        {
            SetFlag(9);
        }
        if (PairList.Any(value => value.Number == 22 && value.Hidden == 3 && value.Target?.NodeId == Node.NodeId))
            SetFlag(10);
        if (PairMap.Any(pair =>
                pair.Key.Number == 32 && pair.Key.Hidden == 4 && pair.Key.Target?.NodeId == Node.NodeId &&
                pair.Value.Number == 42 && pair.Value.Hidden == 5 && pair.Value.Target?.NodeId == Node.NodeId))
        {
            SetFlag(11);
        }
        if (PairSet.Any(value => value.Number == 52 && value.Hidden == 6 && value.Target?.NodeId == Node.NodeId))
            SetFlag(12);
        if (Optional!.Sentinel == 41 && Optional.Value == 12)
            SetFlag(13);
    }

    public bool TryRejectSubtype()
    {
        int beforeBase = Settings.BaseValue;
        int beforeOther = Settings.Other;
        int beforeNested = Settings.Nested.Counter;
        try
        {
            Settings = new AggregateSettingsSubtype();
            return false;
        }
        catch (InvalidOperationException)
        {
            return Settings.BaseValue == beforeBase && Settings.Other == beforeOther &&
                Settings.Nested.Counter == beforeNested;
        }
    }

    public void MutateForClone(int marker)
    {
        Settings.Other = marker;
        Settings.Items!.Add(marker);
        StructState.Counter = marker;
        PairArray[0] = new AggregatePair(marker, "clone", Node, marker);
    }

    internal static void ResetObservations()
    {
        ObservationFlags = 0;
    }

    private int ReentrantDelta()
    {
        Settings.Other = 99;
        return 3;
    }

    private static void SetFlag(int bit)
    {
        ObservationFlags |= 1UL << bit;
    }
}
