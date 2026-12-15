using System.Runtime.Loader;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    /// <summary>
    /// A whole woven array on a <c>[Reference]</c> implementer handed on as an
    /// <c>IReadOnlyList&lt;T&gt;</c> argument, as a tree codec reads it, becomes a call to a
    /// per-field snapshot getter: the scratch array while detached, a copy of native storage
    /// while attached, and null for a null field. Value, direct-reference and
    /// reference-aggregate elements each read through their own snapshot helper.
    /// </summary>
    [Theory]
    [InlineData("dynamic", "Numbers", "ReadReferenceObjectArraySnapshot", "NumberSnapshotCount", "WriteNumbers", 2)]
    [InlineData("collection", "Links", "ReadReferenceObjectArraySnapshot", "LinkSnapshotCount", "WriteLinks", 2)]
    [InlineData(
        "aggregate",
        "AggregateReferenceArray",
        "ReadReferenceObjectReferenceAggregateArraySnapshot",
        "AggregateReferenceSnapshotCount",
        "WriteAggregateReferenceArrayWhole",
        1
    )]
    public void reference_array_read_as_a_read_only_list_weaves_to_a_snapshot(
        string manifest,
        string field,
        string helper,
        string callSite,
        string writeWhole,
        int count
    )
    {
        string unwoven = StageAggregateCompilerFixture(ReferenceArraySnapshotManifest(manifest));
        string dll = StageAggregateCompilerFixture(ReferenceArraySnapshotManifest(manifest));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition reference = woven.MainModule.GetType(StatefulReferenceImplementationType);
            MethodDefinition snapshot = Assert.Single(reference.Methods, method =>
                method.Name == $"<{field}>k__ReferenceArraySnapshot"
            );
            Assert.True(snapshot.ReturnType.IsArray);
            Assert.Empty(snapshot.Parameters);
            Assert.Equal(1, CountCalls(snapshot.Body.Instructions, helper));
            MethodDefinition site = reference.Methods.Single(method => method.Name == callSite);
            Assert.Equal(1, CountCalls(site.Body.Instructions, snapshot.Name));
            Assert.DoesNotContain(site.Body.Instructions, instruction => instruction.OpCode == OpCodes.Ldfld);
        }

        IlVerifyInvocation? ilverify = FindIlVerify();
        if (ilverify is not null)
            Assert.Empty(RunIlVerify(ilverify, dll).Except(RunIlVerify(ilverify, unwoven)));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-array-snapshot-" + Guid.NewGuid().ToString("N"),
            isCollectible: true
        );
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            Type referenceType = loadContext
                .LoadFromAssemblyPath(dll)
                .GetType(StatefulReferenceImplementationType, throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;
            Assert.Equal(count, referenceType.GetMethod(callSite)!.Invoke(root, null));
            referenceType.GetMethod(writeWhole)!.Invoke(root, new object?[] { null });
            Assert.Equal(-1, referenceType.GetMethod(callSite)!.Invoke(root, null));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    private static string ReferenceArraySnapshotManifest(string manifest) =>
        manifest switch
        {
            "dynamic" => StatefulReferenceAllDynamicManifest(),
            "collection" => StatefulReferenceCollectionManifest(),
            _ => StatefulReferenceAggregateRoleManifest(),
        };
}
