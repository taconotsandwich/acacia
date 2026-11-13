using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

/// <summary>
/// A minimal type that references <c>Acacia.Engine</c> (so the compiled fixture
/// carries an engine assembly reference for the marker pass to key on) and holds
/// a method with several statements (so its portable PDB has real sequence
/// points to compare before and after a weave).
/// </summary>
public sealed class SampleFixture
{
    [SerializeField]
    private int _counter;

    /// <summary>Multi-statement body; each statement is a sequence point.</summary>
    public int Accumulate(int amount)
    {
        var next = _counter + amount;
        if (next < 0)
        {
            next = 0;
        }

        _counter = next;
        return _counter;
    }
}

public interface IReferencePayload
{
}

public interface IAlternateReferencePayload
{
}

[Serializable]
public struct ReferenceHolder
{
    [Reference]
    public IReferencePayload? Nested;
}

[Serializable]
public struct ReferenceMapKey
{
    public int Id;
}

[Serializable]
public struct ReferenceCollectionHolder
{
    [Reference]
    public List<IReferencePayload>? Items;
}

[Serializable]
public struct ReferenceAggregateCollections
{
    public int Count;

    public ReferenceHolder Fixed;

    public ReferenceHolder[]? Array;

    public List<ReferenceHolder>? List;

    public Dictionary<string, ReferenceHolder>? Dictionary;

    public HashSet<ReferenceHolder>? Set;
}

public abstract class ReferenceScript : AcaciaScript
{
    [Reference]
    public IReferencePayload? Payload;

    [Reference]
    public IReferencePayload[]? Payloads;

    [Reference]
    public List<IReferencePayload>? PayloadList;

    [Reference]
    public HashSet<IReferencePayload>? PayloadSet;

    [Reference]
    public Dictionary<string, IReferencePayload>? PayloadMap;

    [Reference]
    public Dictionary<ReferenceMapKey, IReferencePayload>? AggregateKeyPayloadMap;

    public ReferenceHolder Holder;

    public ReferenceCollectionHolder CollectionHolder;

    public ReferenceHolder[]? Holders;

    public List<ReferenceHolder>? HolderList;

    public Dictionary<string, ReferenceHolder>? HolderMap;

    public HashSet<ReferenceHolder>? HolderSet;

    public ReferenceAggregateCollections AggregateCollections;

    public IReferencePayload? ReadPayload() => Payload;

    public void WritePayload(IReferencePayload? value) => Payload = value;
}

[Serializable]
public sealed class ReferencePayload : IReferencePayload, IAlternateReferencePayload
{
}

[Serializable]
public sealed class StatefulReferencePayload : IReferencePayload
{
    public int Count = 7;

    public string? Title = "seed";

    [Reference]
    public IReferencePayload? Next;

    [Reference]
    public IReferencePayload[]? Links = new IReferencePayload[2];

    [Reference]
    public List<IReferencePayload>? Items = new();

    [Reference]
    public HashSet<IReferencePayload>? Unique = new();

    [Reference]
    public Dictionary<string, IReferencePayload>? Named = new();

    [Reference]
    public Dictionary<ReferenceMapKey, IReferencePayload>? ByKey = new();

    public int[]? Numbers = { 1, 2 };

    public List<string>? Words = new() { "one" };

    public List<AssetRef<Asset>>? Assets = new() { default };

    public List<Node>? Nodes = new() { null! };

    public List<SampleRequiredComponent>? Components = new() { null! };

    public List<ReferenceMapKey>? AggregateList = new()
    {
        new ReferenceMapKey { Id = 3 },
    };

    public Dictionary<string, int>? Scores = new()
    {
        ["seed"] = 5,
    };

    public Dictionary<ReferenceMapKey, ReferenceMapKey>? AggregateMap = new()
    {
        [new ReferenceMapKey { Id = 4 }] = new ReferenceMapKey { Id = 8 },
    };

    public HashSet<float>? Weights = new() { -0.0f, float.NaN };

    public HashSet<ReferenceMapKey>? AggregateSet = new()
    {
        new ReferenceMapKey { Id = 11 },
    };

    public ReferenceHolder[]? AggregateReferenceArray = new ReferenceHolder[1];

    public List<ReferenceHolder>? AggregateReferenceList = new();

    public Dictionary<string, ReferenceHolder>? AggregateReferenceMap = new();

    public HashSet<ReferenceHolder>? AggregateReferenceSet = new();

    public ReferenceAggregateCollections Nested = new()
    {
        Count = 13,
        Array = new ReferenceHolder[1],
        List = new List<ReferenceHolder>(),
        Dictionary = new Dictionary<string, ReferenceHolder>(),
        Set = new HashSet<ReferenceHolder>(),
    };

    public int ReadCount() => Count;

    public void WriteCount(int value) => Count = value;

    public IReferencePayload? ReadNext() => Next;

    public void WriteNext(IReferencePayload? value) => Next = value;

    public int LinkCount() => Links!.Length;

    public IReferencePayload ReadLink(int index) => Links![index];

    public void WriteLink(int index, IReferencePayload? value) => Links![index] = value!;

    public void WriteLinks(IReferencePayload[]? value) => Links = value;

    public void AddItem(IReferencePayload value) => Items!.Add(value);

    public int ItemCount() => Items!.Count;

    public IReferencePayload ReadItem(int index) => Items![index];

    public void WriteItems(List<IReferencePayload>? value) => Items = value;

    public bool AddUnique(IReferencePayload value) => Unique!.Add(value);

    public bool ContainsUnique(IReferencePayload value) => Unique!.Contains(value);

    public void WriteUnique(HashSet<IReferencePayload>? value) => Unique = value;

    public void WriteNamed(string key, IReferencePayload value) => Named![key] = value;

    public IReferencePayload ReadNamed(string key) => Named![key];

    public void WriteNamedWhole(Dictionary<string, IReferencePayload>? value) => Named = value;

    public void WriteByKey(ReferenceMapKey key, IReferencePayload value) => ByKey![key] = value;

    public IReferencePayload ReadByKey(ReferenceMapKey key) => ByKey![key];

    public void WriteByKeyWhole(
        Dictionary<ReferenceMapKey, IReferencePayload>? value) => ByKey = value;

    public string? ReadTitle() => Title;

    public void WriteTitle(string? value) => Title = value;

    public int NumberCount() => Numbers!.Length;

    public int ReadNumber(int index) => Numbers![index];

    public void WriteNumber(int index, int value) => Numbers![index] = value;

    public void WriteNumbers(int[]? value) => Numbers = value;

    public void AddWord(string value) => Words!.Add(value);

    public int WordCount() => Words!.Count;

    public int AssetCount() => Assets!.Count;

    public int NodeCount() => Nodes!.Count;

    public int ComponentCount() => Components!.Count;

    public void AddAggregate(ReferenceMapKey value) => AggregateList!.Add(value);

    public ReferenceMapKey ReadAggregate(int index) => AggregateList![index];

    public void WriteScore(string key, int value) => Scores![key] = value;

    public int ReadScore(string key) => Scores![key];

    public void WriteAggregateMap(ReferenceMapKey key, ReferenceMapKey value) =>
        AggregateMap![key] = value;

    public ReferenceMapKey ReadAggregateMap(ReferenceMapKey key) => AggregateMap![key];

    public bool AddWeight(float value) => Weights!.Add(value);

    public bool ContainsWeight(float value) => Weights!.Contains(value);

    public bool AddAggregateSet(ReferenceMapKey value) => AggregateSet!.Add(value);

    public ReferenceHolder ReadAggregateReferenceArray(int index) =>
        AggregateReferenceArray![index];

    public void WriteAggregateReferenceArray(int index, ReferenceHolder value) =>
        AggregateReferenceArray![index] = value;

    public void WriteAggregateReferenceArrayWhole(ReferenceHolder[]? value) =>
        AggregateReferenceArray = value;

    // A whole woven array handed on as IReadOnlyList<T>, the way a tree codec reads it.
    public int NumberSnapshotCount() => SnapshotCount(Numbers);

    public int LinkSnapshotCount() => SnapshotCount(Links);

    public int AggregateReferenceSnapshotCount() => SnapshotCount(AggregateReferenceArray);

    private static int SnapshotCount(IReadOnlyList<int>? values) => values?.Count ?? -1;

    private static int SnapshotCount(IReadOnlyList<IReferencePayload>? values) => values?.Count ?? -1;

    private static int SnapshotCount(IReadOnlyList<ReferenceHolder>? values) => values?.Count ?? -1;

    public void AddAggregateReferenceList(ReferenceHolder value) =>
        AggregateReferenceList!.Add(value);

    public void WriteAggregateReferenceMap(string key, ReferenceHolder value) =>
        AggregateReferenceMap![key] = value;

    public bool AddAggregateReferenceSet(ReferenceHolder value) =>
        AggregateReferenceSet!.Add(value);

    public bool ContainsAggregateReferenceSet(ReferenceHolder value) =>
        AggregateReferenceSet!.Contains(value);

    public int ReadNestedCount() => Nested.Count;

    public void WriteNestedCount(int value) => Nested.Count = value;

    public IReferencePayload? ReadNestedFixed() => Nested.Fixed.Nested;

    public void WriteNestedFixed(IReferencePayload? value) => Nested.Fixed.Nested = value;

    public void WriteNestedWhole(ReferenceAggregateCollections value) => Nested = value;

    public void AddNestedList(ReferenceHolder value) => Nested.List!.Add(value);

    public bool AddNestedSet(ReferenceHolder value) => Nested.Set!.Add(value);
}

[Serializable]
public sealed class GenericReferencePayload<T> : IReferencePayload
{
    public T Value = default!;

    public int Tail = 9;

    public T ReadValue() => Value;

    public void WriteValue(T value) => Value = value;

    public int ReadTail() => Tail;

    public void WriteTail(int value) => Tail = value;
}

public static class GenericReferenceContainer<TOuter>
{
    [Serializable]
    public sealed class Payload<TInner> : IReferencePayload
    {
        public int Count = 23;
    }
}

[Serializable]
public abstract class InheritedReferenceBase : IReferencePayload
{
    protected int BaseCount = 3;

    protected string? BaseTitle = "base";

    [Reference]
    protected List<IReferencePayload>? BaseLinks = new();

    protected ReferenceHolder BaseHolder;

    public int ReadBaseCount() => BaseCount;

    public void WriteBaseCount(int value) => BaseCount = value;

    public string? ReadBaseTitle() => BaseTitle;

    public void WriteBaseTitle(string? value) => BaseTitle = value;

    public void AddBaseLink(IReferencePayload value) => BaseLinks!.Add(value);

    public int BaseLinkCount() => BaseLinks!.Count;

    public IReferencePayload ReadBaseLink(int index) => BaseLinks![index];

    public IReferencePayload? ReadBaseNested() => BaseHolder.Nested;

    public void WriteBaseNested(IReferencePayload? value) => BaseHolder.Nested = value;
}

[Serializable]
public sealed class InheritedReferenceA : InheritedReferenceBase
{
    public int ACount = 5;
}

[Serializable]
public sealed class InheritedReferenceB : InheritedReferenceBase
{
    public long BCount = 7;
}

[Serializable]
public class ConcreteInheritedReferenceBase : IReferencePayload
{
    protected int SharedCount = 11;

    public int ReadSharedCount() => SharedCount;

    public void WriteSharedCount(int value) => SharedCount = value;
}

[Serializable]
public sealed class ConcreteInheritedReferenceDerived : ConcreteInheritedReferenceBase
{
    public long DerivedCount = 13;
}

[Serializable]
public sealed class UnrelatedReferencePayload
{
}

[Serializable]
public sealed class AddressReferencePayload : IReferencePayload
{
    [Reference]
    public IReferencePayload[]? Links = new IReferencePayload[1];

    public ref IReferencePayload ElementReference() => ref Links![0];
}

[Serializable]
public sealed class ForgedReferencePayload : IReferencePayload, IAcaciaReferenceObject
{
    public ulong AcaciaReferenceTypeId => 1;

    public ulong AcaciaReferenceLayoutId => 1;

    public ReferenceAttachment AcaciaReferenceAttachment => default;

    public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
    {
    }

    public void ClearAcaciaReferenceScratch()
    {
    }

    public void BindAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
    }

    public void InvalidateAcaciaReference(
        ulong entityBits,
        ulong tableOwnerId,
        ulong referenceId,
        ulong typeId,
        ulong layoutId)
    {
    }
}
