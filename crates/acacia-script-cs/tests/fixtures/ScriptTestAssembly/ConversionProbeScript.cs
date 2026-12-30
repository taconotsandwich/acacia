using Acacia.Engine;

namespace ScriptTestAssembly;

public interface IProbeKept
{
}

[Serializable]
public sealed class ProbeKept : IProbeKept
{
    public int Strength;
}

public interface IProbeRemoved
{
}

[Serializable]
public sealed class ProbeRemoved : IProbeRemoved
{
    public int Rank;
}

public interface IProbeAdded
{
}

[Serializable]
public sealed class ProbeAdded : IProbeAdded
{
    public int Stacks;
}

[Serializable]
public struct ProbeItem
{
    public string Name;
#if CHANGED_SCRIPT_TYPES
    public float Count;
    public float Bonus;
#else
    public int Count;
    public int Obsolete;
#endif
}

[Serializable]
public struct ProbeBadItem
{
    public string Name;
#if CHANGED_SCRIPT_TYPES
    public string Score;
#else
    public int Score;
#endif
}

/// <summary>
/// Exercises every live-reload field conversion and fallback rule when rebuilt with
/// <c>CHANGED_SCRIPT_TYPES</c>.
/// </summary>
public partial class ConversionProbeScript : AcaciaScript, IAwake
{
    public int AwakeCount;
    public int ObservedKeptStrength;
    public int ObservedAddedStacks;
    [Reference]
    public IProbeKept? KeptRef;

#if CHANGED_SCRIPT_TYPES
    public int Added = 42;
    public float RoundedDouble = -1f;
    public float RoundedInt = -1f;
    public float OverflowDouble = 3.25f;
    public short OverflowInt = 17;
    public int NanToInt = 23;
    public int InfToInt = 29;
    public AssetRef<TestStats> AssetSwap;
    public Node? UuidToNodeRef;
    public string NodeRefToString = "node-fallback";
    public AssetRef<NodeAsset> UuidToAssetRef;
    public string AssetRefToString = "asset-fallback";
    public AssetRef<NodeAsset> NodeRefToAssetRef;
    public Node? AssetRefToNodeRef;
    [Reference]
    public IProbeKept? IntToRef;
    public int RefToInt = 31;
    [Reference]
    public IProbeAdded? AddedRef;
    public List<short> FailingList = [5, 6];
    public List<float> ConvertingList = [99f];
    public List<ProbeItem> EvolvingStructList = [];
    public Dictionary<string, ProbeItem> EvolvingStructMap = [];
    public List<ProbeBadItem> FailingStructList =
        [new ProbeBadItem { Name = "fallback", Score = "zero" }];

    public void Awake()
    {
        AwakeCount++;
        ObservedKeptStrength = KeptRef is ProbeKept kept ? kept.Strength : 0;
        AddedRef ??= new ProbeAdded { Stacks = 6 };
        ObservedAddedStacks = AddedRef is ProbeAdded added ? added.Stacks : 0;
    }
#else
    public int Removed = 7;
    public double RoundedDouble = 0.5;
    public int RoundedInt = 1;
    public double OverflowDouble = 1.0;
    public int OverflowInt = 1;
    public float NanToInt = 1f;
    public float InfToInt = 1f;
    public AssetRef<NodeAsset> AssetSwap;
    public string UuidToNodeRef = "";
    public Node? NodeRefToString;
    public string UuidToAssetRef = "";
    public AssetRef<NodeAsset> AssetRefToString;
    public Node? NodeRefToAssetRef;
    public AssetRef<NodeAsset> AssetRefToNodeRef;
    public int IntToRef = 1;
    [Reference]
    public IProbeKept? RefToInt;
    [Reference]
    public IProbeRemoved? RemovedRef;
    public List<int> FailingList = [1];
    public List<int> ConvertingList = [1];
    public List<ProbeItem> EvolvingStructList = [];
    public Dictionary<string, ProbeItem> EvolvingStructMap = [];
    public List<ProbeBadItem> FailingStructList = [];

    public void Awake()
    {
        AwakeCount++;
        if (AwakeCount != 1)
            return;
        RoundedDouble = 0.1;
        RoundedInt = 16_777_217;
        OverflowDouble = 1e300;
        OverflowInt = 100_000;
        NanToInt = float.NaN;
        InfToInt = float.PositiveInfinity;
        AssetSwap = new AssetRef<NodeAsset>(new AssetId(Guid.Parse("01020304-0506-0708-090a-0b0c0d0e0f10")));
        UuidToNodeRef = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";
        NodeRefToString = Node;
        UuidToAssetRef = "31323334-3536-3738-393a-3b3c3d3e3f40";
        AssetRefToString = new AssetRef<NodeAsset>(new AssetId(Guid.Parse("11121314-1516-1718-191a-1b1c1d1e1f20")));
        NodeRefToAssetRef = Node;
        AssetRefToNodeRef = new AssetRef<NodeAsset>(new AssetId(Guid.Parse("21222324-2526-2728-292a-2b2c2d2e2f30")));
        IntToRef = 1;
        RefToInt = new ProbeKept { Strength = 9 };
        KeptRef = new ProbeKept { Strength = 8 };
        RemovedRef = new ProbeRemoved { Rank = 3 };
        FailingList = [1, 100_000];
        ConvertingList = [10, 20];
        EvolvingStructList = [new ProbeItem { Name = "Sword", Count = 3, Obsolete = 99 }];
        EvolvingStructMap = new Dictionary<string, ProbeItem>
        {
            ["main"] = new ProbeItem { Name = "Shield", Count = 5, Obsolete = 12 },
        };
        FailingStructList = [new ProbeBadItem { Name = "Old", Score = 7 }];
    }
#endif
}
