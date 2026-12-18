using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Tests;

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
