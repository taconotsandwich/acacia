using System.Numerics;
using System.Collections.Generic;
using Acacia.Engine;

namespace Acacia.FieldScanner.TestFixtures;

/// <summary>Simple script with two ECS-backed serialized fields (float and int).</summary>
public partial class SimpleScript : AcaciaScript
{
    public float Speed = 12.5f;
    public int Health = 42;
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
    public string NullLabel;
    public List<int> Scores = new() { 3, 5 };
    public List<int> NullScores;
    public Vector2[] Vector2Array =
    [
        new Vector2(1.25f, -2.5f),
        new Vector2(3.75f, 4.5f),
    ];
    public List<Vector3> Vector3List =
    [
        new Vector3(1f, 2f, 3f),
        new Vector3(-4f, -5f, -6f),
    ];
    public Vector4[] Vector4Array = [new Vector4(1f, 2f, 3f, 4f)];
    public List<Quaternion> QuaternionList =
    [
        new Quaternion(0f, 0.5f, 0f, 1f),
        new Quaternion(1f, 0f, 0f, -0.5f),
    ];
}

/// <summary>Script with an authored asset reference.</summary>
public partial class AssetRefScript : AcaciaScript
{
    [SerializeField] private AssetRef<NodeAsset> _node_asset;
}

/// <summary>Data asset mirroring BrowserQuest's WeaponStatsData -- scalar fields.</summary>
public class WeaponStatsData : AcaciaData
{
    public string kind = "";
    public int level = 1;
    public int power = 1;
}

/// <summary>Data asset with a string array -- mirrors DialogData.lines.</summary>
public class DialogData : AcaciaData
{
    public string kind = "";
    public string[] lines = System.Array.Empty<string>();
}

/// <summary>Data asset exercising every supported scalar/array/enum data field,
/// plus an AssetRef field harvested as a typed `assetRef` manifest entry and
/// loaded via AssetRef&lt;T&gt;.TryParse in the runtime populate delegate.</summary>
public enum LootRarity { Common, Rare, Epic }
public class AllDataTypes : AcaciaData
{
    public int intField;
    public float floatField;
    public double doubleField;
    public bool boolField;
    public long longField;
    public byte byteField;
    public string stringField = "";
    public Vector2 vec2Field;
    public Vector3 vec3Field;
    public Vector4 vec4Field;
    public Quaternion quatField;
    public LootRarity rarity;
    public int[] intArray = System.Array.Empty<int>();
    public long[] longArray = System.Array.Empty<long>();
    public float[] floatArray = System.Array.Empty<float>();
    public string[] stringArray = System.Array.Empty<string>();
    // AssetRef is harvested as a typed `assetRef` manifest entry (asset_type
    // keyed by the "Node" catalog type) and converted via AssetRef<NodeAsset>.TryParse.
    public AssetRef<NodeAsset> nodeAsset;
}

/// <summary>Abstract data base -- must be excluded from the manifest (no TOML
/// type header is ever written for a non-instantiable type).</summary>
public abstract class AbstractData : AcaciaData
{
    public int shared;
}
