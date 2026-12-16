using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace ScriptTestAssembly;

[Serializable]
public struct WovenSlots
{
    public List<int> Slots;
}

[Serializable]
public struct WovenStat
{
    public int Health;
}

[Serializable]
public struct WovenLink
{
    [Reference]
    public WovenCollections? Target;
}

/// <summary>
/// A <c>[Reference]</c> implementer: the Weaver turns its collection and array fields into
/// live views and forwarders over native storage, and its tree codec must take them as
/// interfaces those views implement, null included.
/// </summary>
[Serializable]
public sealed class WovenCollections
{
    public List<int> Levels = new();
    public HashSet<string>? Tags = new();
    public Dictionary<string, int> Scores = new();
    public WovenSlots Loadout;
    public List<WovenStat> History = new();
    public Dictionary<string, WovenStat> ByName = new();
    public int[]? Steps;
    public string[]? Names;
    public WovenStat[]? Stats;
    public WovenLink[]? Chain;

    [Reference]
    public List<WovenCollections>? Links;

    [Reference]
    public HashSet<WovenCollections>? Peers;

    [Reference]
    public Dictionary<string, WovenCollections>? Named;

    [Reference]
    public WovenCollections[]? Others;
}

/// <summary>
/// Holds a <see cref="WovenCollections"/> in a <c>[Reference]</c> field. The first Awake
/// stores one; every Awake round-trips the held object through <see cref="TreeSerializer"/>
/// and reports what it reads back in <see cref="Observation"/>.
/// </summary>
public partial class WovenCollectionReferenceScript : AcaciaScript, IAwake
{
    /// <summary>Every bit of <see cref="Observation"/>; <see cref="WovenCollectionsSample.Observe"/> names them.</summary>
    public const int AllObserved = 0b1111;

    [Reference]
    public WovenCollections? Held;

    public int Observation;
    public int AwakeCount;

    public void Awake()
    {
        AwakeCount++;
        if (AwakeCount == 1)
            Held = WovenCollectionsSample.Create();
        Observation = WovenCollectionsSample.Observe(Held);
    }
}

internal static class WovenCollectionsSample
{
    /// <summary>A root with every field filled, and a child that leaves its collections and arrays null.</summary>
    internal static WovenCollections Create()
    {
        var child = new WovenCollections
        {
            Levels = new List<int> { 7 },
            Tags = null,
            Loadout = new WovenSlots { Slots = new List<int>() },
        };
        return new WovenCollections
        {
            Levels = new List<int> { 1, 2, 3 },
            Tags = new HashSet<string> { "fire", "ice" },
            Scores = new Dictionary<string, int> { ["gold"] = 5, ["silver"] = 9 },
            Loadout = new WovenSlots
            {
                Slots = new List<int> { 4, 8 },
            },
            History = new List<WovenStat>
            {
                new() { Health = 30 },
                new() { Health = 12 },
            },
            ByName = new Dictionary<string, WovenStat> { ["boss"] = new() { Health = 99 } },
            Steps = new[] { 4, 6 },
            Names = new[] { "north" },
            Stats = new[] { new WovenStat { Health = 40 } },
            Chain = new[] { new WovenLink { Target = child } },
            Links = new List<WovenCollections> { child },
            Peers = new HashSet<WovenCollections> { child },
            Named = new Dictionary<string, WovenCollections> { ["child"] = child },
            Others = new[] { child },
        };
    }

    /// <summary>
    /// Bit 0: <paramref name="held"/> is attached to native storage and reads the sample
    /// through its views. Bit 1: a tree copy of it reads the sample. Bit 2: reading the
    /// child's tree into <paramref name="held"/> nulls its collections and arrays. Bit 3:
    /// reading the copy's tree into <paramref name="held"/> writes the sample back.
    /// </summary>
    internal static int Observe(WovenCollections? held)
    {
        if (held is null)
            return 0;
        bool attached = (object)held is IAcaciaReferenceObject { AcaciaReferenceAttachment.IsAttached: true };
        int observation = attached && Matches(held) ? 1 << 0 : 0;
        WovenCollections copy = TreeSerializer.Read<WovenCollections>(TreeSerializer.Write(held), TreeLoadMode.Strict);
        if (!ReferenceEquals(copy, held) && Matches(copy))
            observation |= 1 << 1;
        WovenCollections target = held;
        TreeSerializer.ReadInto(ref target, TreeSerializer.Write(copy.Links![0]), TreeLoadMode.Strict);
        if (ReferenceEquals(target, held) && IsChild(held))
            observation |= 1 << 2;
        TreeSerializer.ReadInto(ref target, TreeSerializer.Write(copy), TreeLoadMode.Strict);
        if (ReferenceEquals(target, held) && Matches(held))
            observation |= 1 << 3;
        return observation;
    }

    private static bool Matches(WovenCollections root)
    {
        // A woven collection field reads as a view, which the Weaver lets no code test for
        // null; it is handed on as an interface the view implements, as the tree codec does.
        WovenSlots loadout = root.Loadout;
        if (
            loadout.Slots is null
            || root.Links!.Count != 1
            || root.Peers!.Count != 1
            || root.Named!.Count != 1
            || root.Chain!.Length != 1
        )
            return false;
        WovenCollections child = root.Links[0];
        // An element whose fields hold references is read whole, not through its address.
        WovenLink link = root.Chain[0];
        return root.Levels.Count == 3
            && root.Levels[0] == 1
            && root.Levels[1] == 2
            && root.Levels[2] == 3
            && root.Tags!.Count == 2
            && root.Tags.Contains("fire")
            && root.Tags.Contains("ice")
            && root.Scores.Count == 2
            && root.Scores["gold"] == 5
            && root.Scores["silver"] == 9
            && loadout.Slots.Count == 2
            && loadout.Slots[0] == 4
            && loadout.Slots[1] == 8
            && root.History.Count == 2
            && root.History[0].Health == 30
            && root.History[1].Health == 12
            && root.ByName.Count == 1
            && root.ByName["boss"].Health == 99
            && root.Steps!.Length == 2
            && root.Steps[0] == 4
            && root.Steps[1] == 6
            && root.Names!.Length == 1
            && root.Names[0] == "north"
            && root.Stats!.Length == 1
            && root.Stats[0].Health == 40
            && ReferenceEquals(link.Target, child)
            && root.Others!.Length == 1
            && ReferenceEquals(root.Others[0], child)
            && ReferenceEquals(child, root.Named["child"])
            && root.Peers.Contains(child)
            && IsChild(child);
    }

    private static bool IsChild(WovenCollections child) =>
        child.Levels.Count == 1
        && child.Levels[0] == 7
        && child.Scores.Count == 0
        && child.History.Count == 0
        && child.ByName.Count == 0
        && Absent(child.Tags)
        && Absent(child.Links)
        && Absent(child.Peers)
        && Absent(child.Named)
        && Absent(child.Steps)
        && Absent(child.Names)
        && Absent(child.Stats)
        && Absent(child.Chain)
        && Absent(child.Others);

    private static bool Absent(IReadOnlySet<string>? values) => TreeWriter.IsNull(values);

    private static bool Absent(IReadOnlyList<WovenCollections>? values) => TreeWriter.IsNull(values);

    private static bool Absent(IReadOnlySet<WovenCollections>? values) => TreeWriter.IsNull(values);

    private static bool Absent(IReadOnlyDictionary<string, WovenCollections>? values) => TreeWriter.IsNull(values);

    private static bool Absent(IReadOnlyList<int>? values) => TreeWriter.IsNull(values);

    private static bool Absent(IReadOnlyList<string>? values) => TreeWriter.IsNull(values);

    private static bool Absent(IReadOnlyList<WovenStat>? values) => TreeWriter.IsNull(values);

    private static bool Absent(IReadOnlyList<WovenLink>? values) => TreeWriter.IsNull(values);
}
