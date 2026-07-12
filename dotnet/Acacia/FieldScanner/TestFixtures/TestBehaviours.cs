using System.Numerics;
using System.Collections.Generic;
using Acacia.Engine;

namespace Acacia.FieldScanner.TestFixtures;

/// <summary>Simple script with two ECS-backed serialized fields (float and int).</summary>
[RenamedFrom("Acacia.FieldScanner.TestFixtures.LegacySimpleScript")]
[RenamedFrom("Acacia.FieldScanner.TestFixtures.OldSimpleScript")]
public partial class SimpleScript : AcaciaScript
{
    [RenamedFrom("Velocity")]
    [RenamedFrom("WalkSpeed")]
    public float Speed = 12.5f;
    [RenamedFrom("HitPoints")]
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

[Serializable]
public struct AggregatePair
{
    [RenamedFrom("OldX")]
    public int X;
    [RenamedFrom("LegacyLabel")]
    public string Label;
}

[Serializable]
public struct NestedAggregatePair
{
    [RenamedFrom("OldNested")]
    public AggregatePair Nested;
    [RenamedFrom("Active")]
    public bool Enabled;
}

/// <summary>Script exercising aggregate element, dictionary key/value, and set layouts.</summary>
[RenamedFrom("Acacia.FieldScanner.TestFixtures.LegacyAggregateCollectionScript")]
[RenamedFrom("Acacia.FieldScanner.TestFixtures.OldAggregateCollectionScript")]
public partial class AggregateCollectionScript : AcaciaScript
{
    [RenamedFrom("OldPoints")]
    public AggregatePair[] Points =
    [
        new AggregatePair { X = 1, Label = "a" },
    ];
    [RenamedFrom("OldTrail")]
    public List<NestedAggregatePair> Trail =
    [
        new NestedAggregatePair
        {
            Nested = new AggregatePair { X = 2, Label = "b" },
            Enabled = true,
        },
    ];
    [RenamedFrom("OldLookup")]
    public Dictionary<AggregatePair, AggregatePair> Lookup = new()
    {
        [new AggregatePair { X = 3, Label = "k" }] = new AggregatePair { X = 4, Label = "v" },
    };
    [RenamedFrom("OldUnique")]
    public HashSet<AggregatePair> Unique =
    [
        new AggregatePair { X = 5, Label = "s" },
    ];
}

[Serializable]
public sealed class AggregateRootSettings
{
    [RenamedFrom("HitPoints")]
    public int Health = 7;
    [RenamedFrom("Name")]
    public string Label = "scanner";
    [RenamedFrom("Stages")]
    public List<int> Levels = [1, 2];
}

[Serializable]
public struct AggregateRootMotion
{
    [RenamedFrom("Velocity")]
    public float Speed;
}

public partial class AggregateRootScript : AcaciaScript
{
    [RenamedFrom("Config")]
    public AggregateRootSettings Stats = new();
    [RenamedFrom("Movement")]
    public AggregateRootMotion Motion = new() { Speed = 2.5f };
    public int stats__health = 11;
}

public interface IScannerAbility { }

[Serializable]
public sealed class FireScannerAbility : IScannerAbility
{
    public int Power = 9;
    [Reference] public IScannerAbility? Next;
}

[Serializable]
[RenamedFrom("Acacia.FieldScanner.TestFixtures.LegacyIceScannerAbility")]
public sealed class IceScannerAbility : IScannerAbility
{
    public float Slow = 0.5f;
}

[Serializable]
public struct ScannerAbilitySlot
{
    [Reference] public IScannerAbility? Ability;
    public int Weight;
}

public partial class ReferenceScript : AcaciaScript
{
    [Reference] public IScannerAbility? Ability;
    [Reference] public IScannerAbility[]? AbilityArray;
    [Reference] public List<IScannerAbility>? Abilities;
    [Reference] public HashSet<IScannerAbility>? UniqueAbilities;
    [Reference] public Dictionary<string, IScannerAbility>? NamedAbilities;
    public List<ScannerAbilitySlot>? Slots;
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
