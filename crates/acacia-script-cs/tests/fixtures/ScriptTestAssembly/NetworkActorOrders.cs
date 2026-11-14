using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;

namespace ScriptTestAssembly;

/// <summary>An enum whose values are not its member order, as the Rust peer's Mood is.</summary>
public enum Mood : byte
{
    Calm = 1,
    Angry = 4,
    Sleepy = 2,
}

/// <summary>A [Flags] enum, whose combinations the Rust peer sends as Flags&lt;Access&gt;.</summary>
[Flags]
public enum Access : ushort
{
    None = 0,
    Read = 1,
    Write = 2,
    All = Read | Write,
    Shared = 128,
}

/// <summary>A team whose members may each lead a team: two structs that hold each other.</summary>
[Serializable]
public struct Team
{
    public string Name;
    public Member[] Members;

    public static bool Same(Team left, Team right) =>
        left.Name == right.Name
        && left.Members.Length == right.Members.Length
        && left.Members.Zip(right.Members).All(pair => pair.First.Id == pair.Second.Id
            && pair.First.Lead.HasValue == pair.Second.Lead.HasValue
            && (!pair.First.Lead.HasValue || Same(pair.First.Lead.Value, pair.Second.Lead!.Value)));
}

/// <summary>A team member, who may lead a team of their own.</summary>
[Serializable]
public struct Member
{
    public int Id;
    public Team? Lead;
}

/// <summary>Every engine type an RPC sends, an enum, a [Flags] enum, a list of itself and structs that hold each other, which a Rust peer exchanges as a NetWire struct.</summary>
[Serializable]
public struct Order
{
    public AssetRef<NodeAsset> Asset;
    public Color Tint;
    public Guid Id;
    public Color32 Shade;
    public Vector2Int Cell;
    public Vector3Int Voxel;
    public Rect Area;
    public RectInt Tiles;
    public Matrix4x4 Transform;
    public Vector2 Offset;
    public Vector3 Position;
    public Vector4 Plane;
    public Quaternion Rotation;
    public Mood Mood;
    public Access Rights;
    public string Note;
    public List<Order> Followups;
    public Team Crew;

    /// <summary>The order both peers send; the Rust test builds the same one.</summary>
    public static Order Sample() => new()
    {
        Asset = new AssetRef<NodeAsset>(new AssetId(Guid.Parse("01020304-0506-0708-090a-0b0c0d0e0f10"))),
        Tint = new Color(1f, 0.5f, 0.25f, 1f),
        Id = Guid.Parse("a1a2a3a4-b1b2-c1c2-d1d2-d3d4d5d6d7d8"),
        Shade = new Color32(1, 2, 3, 200),
        Cell = new Vector2Int(-1, 70000),
        Voxel = new Vector3Int(0, -2, int.MaxValue),
        Area = new Rect(0.5f, -1.5f, 3f, 4f),
        Tiles = new RectInt(new Vector2Int(-5, 6), new Vector2Int(7, 8)),
        Transform = new Matrix4x4(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16),
        Offset = new Vector2(1f, -1f),
        Position = new Vector3(1f, 2f, 3f),
        Plane = new Vector4(0f, 1f, 0f, -2f),
        Rotation = new Quaternion(0f, 0.6f, 0f, 0.8f),
        Mood = Mood.Angry,
        Rights = Access.Read | Access.Shared,
        Note = "order",
        Followups = new List<Order>
        {
            new() { Mood = Mood.Calm, Note = "child", Followups = new List<Order>(), Crew = new Team { Name = "", Members = Array.Empty<Member>() } },
        },
        Crew = new Team
        {
            Name = "crew",
            Members = new[]
            {
                new Member { Id = 1, Lead = new Team { Name = "watch", Members = new[] { new Member { Id = 2 } } } },
                new Member { Id = 3 },
            },
        },
    };

    public static bool Same(Order left, Order right) =>
        left.Asset == right.Asset && left.Tint == right.Tint && left.Id == right.Id
        && left.Shade == right.Shade && left.Cell == right.Cell && left.Voxel == right.Voxel
        && left.Area == right.Area && left.Tiles == right.Tiles && left.Transform == right.Transform
        && left.Offset == right.Offset && left.Position == right.Position && left.Plane == right.Plane
        && left.Rotation == right.Rotation && left.Mood == right.Mood && left.Rights == right.Rights
        && left.Note == right.Note
        && left.Followups.Count == right.Followups.Count
        && left.Followups.Zip(right.Followups).All(pair => Same(pair.First, pair.Second))
        && Team.Same(left.Crew, right.Crew);
}

public partial class NetworkActor
{
    internal Order? LastOrder;

    [ServerRpc]
    private void Command(Order order) => LastOrder = order;

    [ClientRpc]
    private void Echo(Order order) => LastOrder = order;
}

public static class NetworkOrderProbe
{
    /// <summary>Sends Echo with <see cref="Order.Sample"/> to every client.</summary>
    [UnmanagedCallersOnly]
    public static int SendEcho(ulong handle)
    {
        try
        {
            ScriptThread.MarkCurrent();
            ((NetworkActor)MarshalHelper.GetBehaviour(handle)!).SendEcho(Order.Sample());
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }

    /// <summary>0 when the last order received is <see cref="Order.Sample"/>.</summary>
    [UnmanagedCallersOnly]
    public static int VerifyOrder(ulong handle)
    {
        try
        {
            ScriptThread.MarkCurrent();
            var actor = (NetworkActor)MarshalHelper.GetBehaviour(handle)!;
            if (actor.LastOrder is Order order && Order.Same(order, Order.Sample())) return 0;
            Console.Error.WriteLine($"Order mismatch: received={actor.LastOrder.HasValue}");
            return 1;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return -1;
        }
    }
}
