namespace Acacia.Engine.Tests;

// A data asset with a nested [table] field and an [[array-of-tables]] field, exercising the
// generated nested-binding path (finding #36).
public class NestedDataAsset : AcaciaDataAsset
{
    public string name = "";
    public float[] weights = Array.Empty<float>();
    public AtlasGrid? atlas;
    public List<BlockRecord>? blocks;
}
