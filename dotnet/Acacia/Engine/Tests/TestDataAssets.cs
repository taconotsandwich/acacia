namespace Acacia.Engine.Tests;

// Test-only concrete AcaciaDataAsset subclass. The source generator runs against the test assembly
// (the SourceGenerator project is referenced as an Analyzer), so this gets registered with a
// generated Populate just like a game data class.
public class TestDataAsset : AcaciaDataAsset
{
    public float Damage = 10.0f;
    public int Level = 1;
    public string Name = "Default";
}

// A data asset with a nested [table] field and an [[array-of-tables]] field, exercising the
// generated nested-binding path (finding #36).
public class NestedDataAsset : AcaciaDataAsset
{
    public string name = "";
    public float[] weights = Array.Empty<float>();
    public AtlasGrid? atlas;
    public List<BlockRecord>? blocks;
}

[Serializable]
public class AtlasGrid
{
    public int columns = 1;
    public int rows = 1;
    public float uv_inset;
}

[Serializable]
public class BlockRecord
{
    public int id;
    public string label = "";
}

// A data asset whose array-of-tables binds to a fixed array field (not a List).
public class NestedArrayDataAsset : AcaciaDataAsset
{
    public OreRule[]? ores;
}

[Serializable]
public class OreRule
{
    public int block;
    public int veins;
}

public enum HarvestedRarity { Common = 4, Rare = 16, Epic = 64 }
public enum HarvestedSigned : long { Negative = -9000000000, Positive = 9000000000 }
public enum HarvestedWide : ulong { Small = 1, Large = 18000000000000000000 }

public class EnumDataAsset : AcaciaDataAsset
{
    public HarvestedRarity rarity;
    public HarvestedSigned signed;
    public HarvestedWide wide;
}
