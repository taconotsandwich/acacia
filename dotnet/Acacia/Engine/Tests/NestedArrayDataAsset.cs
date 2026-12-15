namespace Acacia.Engine.Tests;

// A data asset whose array-of-tables binds to a fixed array field (not a List).
public class NestedArrayDataAsset : AcaciaDataAsset
{
    public OreRule[]? ores;
}
