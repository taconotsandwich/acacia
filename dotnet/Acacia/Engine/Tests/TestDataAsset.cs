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
