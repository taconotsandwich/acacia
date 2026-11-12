using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tests;

// Types the value-tree codec generator runs over in this test assembly.

public enum TreeDamage { Blunt, Fire = 3, Ice }

[Serializable]
public sealed class TreeLeafSet
{
    public bool flag = true;
    public sbyte tiny = -3;
    public byte small = 200;
    public short shortValue = -300;
    public ushort ushortValue = 60000;
    public int count = 7;
    public uint unsignedCount = 4_000_000_000;
    public long big = long.MinValue;
    public ulong huge = ulong.MaxValue;
    public char letter = 'é';
    public float speed = 1.5f;
    public double precise = 0.1;
    public string? title = "hero";
    public TreeDamage damage = TreeDamage.Fire;
    public Guid id = new("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0");
    public Vector2 v2 = new(1f, 2f);
    public Vector3 v3 = new(1f, 2f, 3f);
    public Vector4 v4 = new(1f, 2f, 3f, 4f);
    public Quaternion rotation = Quaternion.Identity;
    public Matrix4x4 matrix = Matrix4x4.Identity;
    public Color color = new(0.25f, 0.5f, 0.75f, 1f);
    public Color32 color32 = new(1, 2, 3, 4);
    public Rect rect = new(1f, 2f, 3f, 4f);
    public RectInt rectInt = new(new Vector2Int(1, 2), new Vector2Int(3, 4));
    public RangeInt range = new(5, 6);
    public Vector2Int v2i = new(-1, 2);
    public Vector3Int v3i = new(1, -2, 3);
    public EntityRef entity;
    public AssetRef<TextureAsset> texture;
    public int? maybe;
    public int? present = 4;
}

[Serializable]
public sealed class TreeAction
{
    public string name = "";
    public TreeDamage damageType;
    public int power = 5;
}

[Serializable]
public struct TreeStats
{
    public int health = 100;
    public float speed = 1f;

    public TreeStats()
    {
    }
}

[Serializable]
public sealed class TreeCollections
{
    public int[] scores = { 3, 1, 2 };
    public List<string?> names = new() { "b", "a" };
    public HashSet<string> tags = new(StringComparer.OrdinalIgnoreCase) { "zeta", "Alpha" };
    public HashSet<int> numbers = new() { 10, -2, 7 };
    public HashSet<TreeDamage> damages = new() { TreeDamage.Ice, TreeDamage.Blunt };
    public Dictionary<string, int> costs = new() { ["$gold"] = 5, ["wood"] = 2 };
    public Dictionary<TreeDamage, float> resist = new() { [TreeDamage.Fire] = 0.5f };
    public Dictionary<int, string> slots = new() { [-1] = "off", [2] = "main" };
    public Dictionary<ulong, bool> flags = new() { [ulong.MaxValue] = true };
    public List<TreeAction> actions = new();
    public TreeAction?[] optional = Array.Empty<TreeAction?>();
    public Dictionary<string, TreeStats> stats = new();
    public List<int?> maybes = new();
}

[Serializable]
public sealed class TreeSecret
{
    [SerializeField] private int hidden = 3;
    [SerializeField] internal string note = "n";

    public int Hidden
    {
        get => hidden;
        set => hidden = value;
    }
}

[Serializable]
public struct TreeRange<T>
{
    public T min;
    public T max;
    [SerializeField] private T step;

    public T Step
    {
        get => step;
        set => step = value;
    }
}

[Serializable]
public sealed class TreeHolder
{
    public TreeRange<int> span;
    public TreeRange<float> ratio;
    public TreeSecret secret = new();
    public TreeStats stats = new();
    public TreeHolder? child;
}

public interface ITreeAbility
{
}

[Serializable]
public sealed class TreeDash : ITreeAbility
{
    public float distance = 2f;
}

[Serializable]
public sealed class TreeChain : ITreeAbility
{
    public string label = "";
    [Reference] public ITreeAbility? next;
}

/// <summary>Not <c>[Serializable]</c>, so no <c>[Reference]</c> field may hold it.</summary>
public sealed class TreeBlink : ITreeAbility
{
}

[Serializable]
public sealed class TreeAbilityBook
{
    [Reference] public ITreeAbility? first;
    [Reference] public ITreeAbility? second;
    [Reference] public List<ITreeAbility?> all = new();
    [Reference] public Dictionary<string, ITreeAbility?> named = new();
}
