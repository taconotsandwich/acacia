using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct AggregateKey
{
    public int Code;
    [SerializeField]
    private float _weight;

    public AggregateKey(int code, float weight)
    {
        Code = code;
        _weight = weight;
    }

    public readonly float Weight => _weight;
}

[Serializable]
public struct AggregateValue
{
    public int Count;
    public string? Name;
    public Vector2 Point;

    public void Increment()
    {
        Count++;
    }
}

[Serializable]
public struct AggregateNestedValue
{
    [SerializeField]
    private int _value;
    public int Number;

    public readonly int Value => _value;

    public void Set(int value)
    {
        _value = value;
    }

    public void Increment()
    {
        _value++;
    }
}

public struct AggregateNonSerializableNested
{
    public int Value;
}

[Serializable]
public struct AggregateWithNonSerializableNested
{
    public AggregateNonSerializableNested Nested;
}

[Serializable]
public class AggregateBox<T>
{
    [SerializeField]
    private T _value = default!;

    public T Value => _value;

    public void Set(T value)
    {
        _value = value;
    }
}

public class AggregateBoxViewBase
{
    private readonly AggregateBox<int> _box;

    protected AggregateBoxViewBase(AggregateBox<int> box)
    {
        _box = box;
    }

    public virtual void Mutate(int value)
    {
        _box.Set(value);
    }
}

public sealed class AggregateBoxView : AggregateBoxViewBase
{
    public AggregateBoxView(AggregateBox<int> box)
        : base(box)
    {
    }
}

public struct AggregateAliasWrapper
{
    public List<string> Items;

    public AggregateAliasWrapper(List<string> items)
    {
        Items = items;
    }
}

public struct AggregateAliasGenericWrapper<T>
{
    public T Value;

    public AggregateAliasGenericWrapper(T value)
    {
        Value = value;
    }
}

[Serializable]
public struct AggregateStructBox<T>
{
    public T Value;
}

[Serializable]
public class AggregateGenericOuter<TOuter>
{
    [Serializable]
    public sealed class Inner<TInner>
    {
        [SerializeField]
        private TOuter _outer = default!;
        [SerializeField]
        private TInner _inner = default!;

        public void Set(TOuter outer, TInner inner)
        {
            _outer = outer;
            _inner = inner;
        }
    }
}

[Serializable]
public struct AggregateCtorState
{
    public int Value;

    [NonSerialized]
    public int Sentinel;

    public AggregateCtorState()
    {
        Value = 0;
        Sentinel = 41;
    }
}

[Serializable]
public sealed class AggregateCtorContainer
{
    public AggregateCtorState Nested;
}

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

    public T GetGenericWrapper<T>() where T : struct =>
        (T)(object)new AggregateAliasWrapper(Labels!);

    public T? GetNullableGenericWrapper<T>() where T : struct =>
        (T)(object)new AggregateAliasWrapper(Labels!);

    public T Echo<T>(T value) => value;

    public T? EchoNullable<T>(T value) where T : struct => value;
}

[Serializable]
public sealed class AggregateRootSubtype : AggregateRoot
{
}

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

public abstract class AggregateAliasMutationScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public void MutateLocalAlias(int value)
    {
        AggregateRoot snapshot = Settings;
        snapshot.Nested.Number = value;
    }
}

public abstract class AggregateIntermediateCollectionScript : AcaciaScript
{
    [NonSerialized]
    private List<AggregateWithNonSerializableNested> Values = [];
}

[Serializable]
public struct AggregateStructRoot
{
    [SerializeField]
    private int _secret;
    public AggregateNestedValue Nested;
    public int[]? Samples;

    public readonly int Secret => _secret;

    public void SetSecret(int value)
    {
        _secret = value;
    }
}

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

[Serializable]
public sealed class PrivateCtorAggregateRoot
{
    public int Value;

    [NonSerialized]
    public int Sentinel;

    private PrivateCtorAggregateRoot()
    {
        Sentinel = 73;
    }

    public static PrivateCtorAggregateRoot Create() => new();
}

public abstract class PrivateCtorAggregateRootScript : AcaciaScript
{
    [NonSerialized]
    private PrivateCtorAggregateRoot Settings = PrivateCtorAggregateRoot.Create();

    public PrivateCtorAggregateRoot Snapshot() => Settings;

    public void ReplaceNull() => Settings = null!;
}

[Serializable]
public class AggregateBase<T>
{
    [SerializeField]
    private T _baseValue = default!;

    public T BaseValue => _baseValue;
}

[Serializable]
public sealed class AggregateDerived : AggregateBase<int>
{
    public int Own;
}

public abstract class AggregateInheritedRootScript : AcaciaScript
{
    [NonSerialized]
    private AggregateDerived Settings = new();

    public int SnapshotBase() => Settings.BaseValue;

    public int SnapshotOwn() => Settings.Own;

    public void MutateOwn(int value) => Settings.Own = value;
}

public abstract class AggregateBranchMutationScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public void Mutate(bool first)
    {
        Settings.Nested.Number = first ? 1 : 2;
    }
}

public abstract class AggregateRefEscapeScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public ref int Escape() => ref Settings.Nested.Number;
}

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

public abstract class AggregateAliasReturnScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public void MutateItemsView() => Settings.ItemsView!.Add("lost");

    public void MutateChildView() => Settings.ChildView!.Set(1);

    public void MutateRef() => Settings.RefNumber++;

    public void MutateItemsMethod() => Settings.GetItems()!.Add("lost");

    public void MutateChildMethod() => Settings.GetChild()!.Set(1);

    public void MutateObjectCast() => ((List<string>)Settings.GetObject()).Add("lost");

    public void MutateInterface() => Settings.ItemsViewAsIList.Add("lost");

    public void MutateBase() => Settings.GetBaseView().Mutate(1);

    public void MutateWrapper() => Settings.GetWrapper().Items.Add("lost");

    public void MutateNullableWrapper() =>
        Settings.GetNullableWrapper()!.Value.Items.Add("lost");

    public void MutateGenericWrapper() => Settings.GetGenericWrapper().Value.Add("lost");

    public void MutateGenericMethodWrapper() =>
        Settings.GetGenericWrapper<AggregateAliasWrapper>().Items.Add("lost");

    public void MutateNullableGenericMethodWrapper() =>
        Settings.GetNullableGenericWrapper<AggregateAliasWrapper>()!.Value.Items.Add("lost");
}

public abstract class AggregateNestedGenericScript : AcaciaScript
{
    [NonSerialized]
    private AggregateGenericOuter<int>.Inner<string> Settings = new();

    public void Replace(int outer, string inner)
    {
        Settings.Set(outer, inner);
    }
}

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

[Serializable]
public sealed class AggregateSharedState
{
    public int Value;
}

public abstract class AggregateSharedRootBaseScript : AcaciaScript
{
    [NonSerialized]
    protected AggregateSharedState Settings = new();

    public int ReadSharedValue() => Settings.Value;
}

public abstract class AggregateSharedRootScriptA : AggregateSharedRootBaseScript
{
}

public abstract class AggregateSharedRootScriptB : AggregateSharedRootBaseScript
{
    [NonSerialized]
    private int Padding = 0;

    public int ReadPadding() => Padding;
}

[Serializable]
public class AggregateHiddenBase
{
    public int Value;
}

[Serializable]
public sealed class AggregateHiddenDerived : AggregateHiddenBase
{
    public new int Value;
}

[Serializable]
public sealed class AggregateNonSerializedHiddenDerived : AggregateHiddenBase
{
    [NonSerialized]
    private new int Value = 0;

    public int ReadHiddenValue() => Value;
}

public abstract class AggregateHiddenScript : AcaciaScript
{
    [NonSerialized]
    private AggregateHiddenDerived Settings = new();

    public int ReadValue() => Settings.Value;
}

public abstract class AggregateNonSerializedHiddenScript : AcaciaScript
{
    [NonSerialized]
    private AggregateNonSerializedHiddenDerived Settings = new();

    public int ReadValue() => Settings.Value;
}
