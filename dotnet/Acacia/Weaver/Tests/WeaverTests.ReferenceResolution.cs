using Acacia.Weaver.Passes;
using Mono.Cecil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    [Fact]
    public void Weave_uses_the_referenced_engine_over_another_one_beside_an_earlier_reference()
    {
        string dll = StageFixture();
        string otherDirectory = ScratchDirectory.Create("acacia-weaver-other-engine-");
        string otherReference = Path.Combine(otherDirectory, "Other.dll");
        File.Copy(FixtureDll, otherReference);
        WriteEngineWithoutMarker(otherDirectory);

        WeaveResult result = Weaver.Run(new WeaveOptions(dll, [otherReference, .. ReferencePaths]));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
    }

    [Fact]
    public void Weave_uses_the_referenced_engine_over_another_one_beside_the_target()
    {
        string dll = StageFixture();
        WriteEngineWithoutMarker(Path.GetDirectoryName(dll)!);

        WeaveResult result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
    }

    [Fact]
    public void Resolver_finds_the_target_before_a_reference_of_the_same_name()
    {
        string dll = StageFixture();
        string referencedCopy = Path.Combine(ScratchDirectory.Create("acacia-weaver-same-name-"), "TestFixtures.dll");
        File.Copy(FixtureDll, referencedCopy);
        using var resolver = new WeaverAssemblyResolver(dll, [referencedCopy, .. ReferencePaths]);

        AssemblyDefinition resolved = resolver.Resolve(
            new AssemblyNameReference("TestFixtures", new Version(1, 0, 0, 0))
        );

        Assert.Equal(dll, resolved.MainModule.FileName);
    }

    [Fact]
    public void Resolver_finds_a_dependency_beside_the_reference_that_needs_it()
    {
        string directory = ScratchDirectory.Create("acacia-weaver-dependency-");
        string reference = Path.Combine(directory, "Vendor.dll");
        string dependency = Path.Combine(directory, "VendorDependency.dll");
        File.Copy(FixtureDll, reference);
        File.Copy(FixtureDll, dependency);
        using var resolver = new WeaverAssemblyResolver(StageFixture(), [reference]);

        AssemblyDefinition resolved = resolver.Resolve(
            new AssemblyNameReference("VendorDependency", new Version(1, 0, 0, 0))
        );

        Assert.Equal(dependency, resolved.MainModule.FileName);
    }

    /// <summary>
    /// Writes an <c>Acacia.Engine.dll</c> that does not define the weave marker, so
    /// a weave that picks it instead of the referenced engine throws.
    /// </summary>
    private static void WriteEngineWithoutMarker(string directory)
    {
        using var engine = AssemblyDefinition.ReadAssembly(ReferencePaths[0]);
        engine.MainModule.GetType(MarkerPass.MarkerFullName).Name = "RenamedMarkerAttribute";
        engine.Write(Path.Combine(directory, "Acacia.Engine.dll"));
    }
}
