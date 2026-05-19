using System.Numerics;
using System.Collections.Generic;
using Acacia.Engine;

namespace Acacia.FieldScanner.TestFixtures;

/// <summary>Simple script with two ECS-backed serialized fields (float and int).</summary>
public partial class SimpleScript : AcaciaScript
{
    public float Speed;
    public int Health;
}

/// <summary>Script exercising all 13 supported fixed serialized field types.</summary>
public partial class AllTypesScript : AcaciaScript
{
    public float FloatVal;
    public int IntVal;
    public bool BoolVal;
    public double DoubleVal;
    public long LongVal;
    public short ShortVal;
    public uint UintVal;
    public ulong UlongVal;
    public byte ByteVal;
    public Vector2 Vec2Val;
    public Vector3 Vec3Val;
    public Vector4 Vec4Val;
    public Quaternion QuatVal;
}

/// <summary>Script with only [NonSerialized] fields -- should produce no sync output.</summary>
public class NonSerializedScript : AcaciaScript
{
    [NonSerialized] public string UnsyncedField = "";
}

/// <summary>Abstract script -- should be skipped by scanner.</summary>
public abstract class AbstractScript : AcaciaScript
{
    public float ShouldBeSkipped;
}

/// <summary>Script with an enum field -- should be synced as underlying int.</summary>
public enum EnemyState { Idle, Patrol, Attack, Dead }
public partial class EnumScript : AcaciaScript
{
    public EnemyState State;
    public float Health;
}

/// <summary>Script with variable-size serialized fields.</summary>
public partial class DynamicScript : AcaciaScript
{
    public string Label = "";
    public List<int> Scores = new();
}

/// <summary>Script with an authored asset reference.</summary>
public partial class AssetRefScript : AcaciaScript
{
    [SerializeField] private AssetRef<NodeAsset> _prefab;
}
