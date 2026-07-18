using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Acacia.Weaver;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{

    [Fact]
    public void Import_woven_assembly_introduces_no_new_ilverify_errors()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping import ILVerify gate.");
            return;
        }

        var unwoven = StageFixture();
        var woven = StageFixture();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths, Import: true));

        var baseline = RunIlVerify(ilverify, unwoven);
        var wovenErrors = RunIlVerify(ilverify, woven);

        var introduced = wovenErrors.Except(baseline).ToList();
        Assert.True(
            introduced.Count == 0,
            "import weave introduced new ILVerify error kinds: " + string.Join(", ", introduced));
    }

    // ------------------------------------------------------------------
    // Import batch: content-addressed cache + retarget plan
    // ------------------------------------------------------------------

    [Fact]
    public void Import_batch_weaves_copy_and_writes_plan_leaving_original_untouched()
    {
        var staged = StageFixture();
        Assert.Null(Weaver.Inspect(staged));

        var cacheDir = Path.Combine(Path.GetTempPath(), "acacia-import-cache-" + Guid.NewGuid().ToString("N"));
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        string metadataOut = Path.Combine(cacheDir, "metadata.txt");
        ImportBatch.Run(new ImportBatchOptions(
            new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut, metadataOut));

        var originals = NonEmptyLines(originalsOut);
        var wovens = NonEmptyLines(wovensOut);
        var metadata = NonEmptyLines(metadataOut);
        Assert.Single(originals);
        Assert.Single(wovens);
        Assert.Equal(wovens, metadata);
        Assert.Equal(Path.GetFullPath(staged), originals[0]);

        // The woven copy lives under the cache, is woven, and carries the facade.
        Assert.StartsWith(Path.GetFullPath(cacheDir), wovens[0]);
        Assert.NotNull(Weaver.Inspect(wovens[0]));
        using (var asm = AssemblyDefinition.ReadAssembly(wovens[0]))
        {
            Assert.Contains(asm.MainModule.Types, t => t.Name == ImportFacadeNaming.TypeName);
        }

        // The original is never mutated.
        Assert.Null(Weaver.Inspect(staged));

        // A second run is a cache hit and writes the identical plan.
        ImportBatch.Run(new ImportBatchOptions(
            new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut, metadataOut));
        Assert.Equal(wovens, NonEmptyLines(wovensOut));

        string currentOriginals = Path.Combine(cacheDir, "current-originals.txt");
        string currentWovens = Path.Combine(cacheDir, "current-wovens.txt");
        string currentMetadata = Path.Combine(cacheDir, "current-metadata.txt");
        ImportBatch.Run(new ImportBatchOptions(
            wovens,
            ReferencePaths,
            cacheDir,
            currentOriginals,
            currentWovens,
            currentMetadata));
        Assert.Empty(NonEmptyLines(currentOriginals));
        Assert.Empty(NonEmptyLines(currentWovens));
        Assert.Equal(wovens, NonEmptyLines(currentMetadata));
    }

    [Fact]
    public void Import_batch_skips_the_engine_and_non_game_references()
    {
        var engineDll = Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll");
        var coreLib = Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll");

        var cacheDir = Path.Combine(Path.GetTempPath(), "acacia-import-skip-" + Guid.NewGuid().ToString("N"));
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        ImportBatch.Run(new ImportBatchOptions(
            new[] { engineDll, coreLib }, ReferencePaths, cacheDir, originalsOut, wovensOut,
            Path.Combine(cacheDir, "metadata.txt")));

        Assert.Empty(NonEmptyLines(originalsOut));
        Assert.Empty(NonEmptyLines(wovensOut));
    }

    [Fact]
    public void Import_batch_runs_full_tier1_for_source_generated_serialized_assembly()
    {
        ulong canonicalTypeId = XxHash64.Hash(
            System.Text.Encoding.UTF8.GetBytes(AggregateRootScriptFqn));
        string manifest = AggregateRootManifest()
            .Replace(
                "\"typeId\":1",
                $"\"typeId\":{canonicalTypeId}",
                StringComparison.Ordinal)
            .Replace(
                "\"rustType\":\"test\"",
                "\"rustType\":\"i32\"",
                StringComparison.Ordinal);
        string staged = StageAggregateCompilerFixture(manifest);
        using (var assembly = AssemblyDefinition.ReadAssembly(
                   staged,
                   new ReaderParameters { InMemory = true }))
        {
            assembly.MainModule.Types.Add(new TypeDefinition(
                ImportFacadeNaming.Namespace(assembly.Name.Name),
                ImportFacadeNaming.TypeName,
                TypeAttributes.Class | TypeAttributes.Public | TypeAttributes.Abstract |
                    TypeAttributes.Sealed,
                assembly.MainModule.TypeSystem.Object));
            assembly.Write(staged);
        }
        string cacheDir = Path.Combine(
            Path.GetTempPath(),
            "acacia-import-source-generated-" + Guid.NewGuid().ToString("N"));
        string originalsOut = Path.Combine(cacheDir, "originals.txt");
        string wovensOut = Path.Combine(cacheDir, "wovens.txt");
        string metadataOut = Path.Combine(cacheDir, "metadata.txt");

        ImportBatch.Run(new ImportBatchOptions(
            [staged],
            ReferencePaths,
            cacheDir,
            originalsOut,
            wovensOut,
            metadataOut));

        string woven = Assert.Single(NonEmptyLines(wovensOut));
        Assert.Equal(woven, Assert.Single(NonEmptyLines(metadataOut)));
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(woven);
        Assert.NotEmpty(shipped.TypeFingerprints);
        using var rewritten = AssemblyDefinition.ReadAssembly(woven);
        TypeDefinition script = rewritten.MainModule.GetType(AggregateRootScriptFqn);
        Assert.Contains(script.Properties, property => property.Name == "Settings");
    }

    // ------------------------------------------------------------------
    // Tier-1 field weave: blob-backed property rewrite
    // ------------------------------------------------------------------
    //
    // TestFixtures.dll never ran the source generator, so it carries no
    // Acacia.Generated.EcsFieldManifest and the field-weave pass no-ops on it.
    // These tests synthesize the exact post-generator shape instead: a game
    // assembly referencing the real engine, one AcaciaScript subclass with a
    // Tier-1 float field (constructor initializer plus read and write sites),
    // and the baked manifest naming that field.

    private const string MoverFqn = "Acacia.Weaver.TestFixtures.SynthesizedMover";

    [Fact]
    public void Tier1_weave_preserves_zero_field_manifest_entry_for_scanner()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false);
        var fieldlessManifest =
            "{\"schemaVersion\":1,\"referenceTypes\":[],\"types\":[{\"fullName\":\"" + MoverFqn +
            "\",\"typeId\":1,\"fixedFields\":[]," +
            "\"dynamicFields\":[],\"aggregateFields\":[]}]}";
        ReplaceManifestJsonRaw(dll, fieldlessManifest);

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var manifest = woven.MainModule.GetType("Acacia.Generated.EcsFieldManifest");
        var json = manifest.Fields.Single(field => field.Name == "Json" && field.IsLiteral);
        Assert.Equal(fieldlessManifest, json.Constant);
    }

    [Fact]
    public void Tier1_weave_rewrites_field_to_blob_property_and_strips_ctor_store()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(MoverFqn);

        // The field is gone; a property with the field's exact name replaced it.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Speed");
        var property = Assert.Single(type.Properties, p => p.Name == "Speed");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadFixedField"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteFixedField"));

        // The constructor's field-initializer store was discarded: the blob is
        // authoritative and is not attached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(0, CountCalls(ctor.Body.Instructions, "set_Speed"));

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "get_Speed"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "set_Speed"));

        // The per-type woven-field table records fieldId:name:offset:size:tag.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("1:Speed:0:4:0", (string)attribute.ConstructorArguments[2].Value);
    }

    [Fact]
    public void Tier1_weave_supports_sbyte_ushort_and_char_value_tags()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withExtendedValueTags: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(MoverFqn);
        foreach (var name in new[] { "Bias", "Capacity", "Marker" })
        {
            Assert.DoesNotContain(type.Fields, field => field.Name == name);
            var property = Assert.Single(type.Properties, property => property.Name == name);
            Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadFixedField"));
            Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteFixedField"));
        }

        var attribute = Assert.Single(
            type.CustomAttributes,
            candidate => candidate.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal(
            "1:Speed:0:4:0;2:Bias:4:1:14;3:Capacity:6:2:15;4:Marker:8:2:16",
            (string)attribute.ConstructorArguments[2].Value);
    }

    [Theory]
    [InlineData(1, 4, 4, "compiled type 'System.Single' maps to tag 0")]
    [InlineData(0, 8, 4, "size/align 8/4")]
    [InlineData(0, 4, 8, "size/align 4/8")]
    public void Tier1_manifest_rejects_fixed_type_and_layout_skew(
        byte tag,
        int size,
        int align,
        string expected)
    {
        var dll = BuildTier1FixtureAssembly(
            withLdflda: false,
            speedTag: tag,
            speedSize: size,
            speedAlign: align);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void Tier1_woven_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier1FixtureAssembly(withLdflda: false);
        var woven = BuildTier1FixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // Unlike the engine (which carries hand-written unsafe/FFI code), the
        // synthesized fixture is fully verifiable IL, so both sides must be
        // completely clean — the woven accessors (span local, indexer,
        // Unsafe.Read/WriteUnaligned) and the ctor's discarded initializer
        // included.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier1_weave_errors_loudly_on_ldflda_of_woven_field()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);

        // A loud error must not leave a half-woven assembly behind.
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_weaves_value_field_leaf_reads_and_rmw_with_leaf_merge()
    {
        var dll = BuildTier46ScalarAddressFixture(ScalarAddressFlaw.None);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AddressScript");
        Assert.DoesNotContain(type.Fields, field => field.Name == "Position");

        var set = type.Methods.Single(method => method.Name == "SetX");
        Assert.Equal(2, CountCalls(set.Body.Instructions, "get_Position"));
        Assert.Equal(1, CountCalls(set.Body.Instructions, "set_Position"));
        Assert.DoesNotContain(set.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldflda &&
            instruction.Operand is FieldReference field && field.Name == "Position");

        var compound = type.Methods.Single(method => method.Name == "AddY");
        Assert.Equal(2, CountCalls(compound.Body.Instructions, "get_Position"));
        Assert.Equal(1, CountCalls(compound.Body.Instructions, "set_Position"));

        var read = type.Methods.Single(method => method.Name == "ReadZ");
        Assert.Equal(1, CountCalls(read.Body.Instructions, "get_Position"));
        Assert.Equal(0, CountCalls(read.Body.Instructions, "set_Position"));

        var format = type.Methods.Single(method => method.Name == "Format");
        Assert.Equal(1, CountCalls(format.Body.Instructions, "get_Position"));
        Assert.Equal(0, CountCalls(format.Body.Instructions, "set_Position"));
    }

    [Theory]
    [InlineData(ScalarAddressFlaw.RefLocal, "byref local")]
    [InlineData(ScalarAddressFlaw.RefReturn, "returned by reference")]
    [InlineData(ScalarAddressFlaw.RefCall, "ref/out/in parameter")]
    [InlineData(ScalarAddressFlaw.Interlocked, "atomic operation")]
    [InlineData(ScalarAddressFlaw.Branch, "control flow")]
    [InlineData(ScalarAddressFlaw.MultiAliasWrite, "alias remains live")]
    [InlineData(ScalarAddressFlaw.GenericOverload, "mutable instance call")]
    public void Tier46_rejects_value_field_address_escapes(
        ScalarAddressFlaw flaw, string expected)
    {
        var dll = BuildTier46ScalarAddressFixture(flaw);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, ex.Message);
        Assert.Contains("AddressScript.Position", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_scalar_address_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var woven = BuildTier46ScalarAddressFixture(ScalarAddressFlaw.None);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier1_weave_errors_loudly_on_constructor_body_write()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withConstructorBodyWrite: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("constructor writes a woven serialized field", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_errors_loudly_on_constructor_called_helper_write()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withConstructorHelperWrite: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("before native field storage is attached", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_rewrites_foreign_constructor_store_instead_of_dropping_it()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withForeignConstructorWrite: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var writer = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.ForeignWriter");
        var ctor = writer.Methods.Single(method => method.IsConstructor && !method.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, instruction => instruction.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(ctor.Body.Instructions, "set_Speed"));
    }

    [Fact]
    public void Tier1_weave_rewrites_cross_instance_store_in_same_type_constructor()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withCrossInstanceConstructorWrite: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var mover = woven.MainModule.GetType(MoverFqn);
        var ctor = mover.Methods.Single(method => method.IsConstructor && method.Parameters.Count == 1);
        Assert.DoesNotContain(ctor.Body.Instructions, instruction => instruction.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(ctor.Body.Instructions, "set_Speed"));
    }

    [Fact]
    public void Tier1_weave_rejects_store_in_same_type_delegating_constructor()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withDelegatingConstructorWrite: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("constructor writes a woven serialized field", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_rejects_derived_constructor_access_to_inherited_woven_field()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withDerivedConstructorAccess: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("inherited woven field", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_rejects_constructor_this_alias_and_static_helper_write()
    {
        foreach (var dll in new[]
                 {
                     BuildTier1FixtureAssembly(withLdflda: false, withSelfAliasWrite: true),
                     BuildTier1FixtureAssembly(withLdflda: false, withStaticHelperWrite: true),
                 })
        {
            var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
            Assert.Contains(MoverFqn + ".Speed", ex.Message);
            Assert.Null(Weaver.Inspect(dll));
        }
    }

    [Fact]
    public void Tier1_weave_allows_constructor_call_on_known_other_instance()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withOtherHelperCall: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var mover = woven.MainModule.GetType(MoverFqn);
        var helper = mover.Methods.Single(method => method.Name == "InitializeOther");
        Assert.Equal(1, CountCalls(helper.Body.Instructions, "set_Speed"));
    }

    [Fact]
    public void Tier1_weave_rejects_constructor_this_flow_through_all_helper_shapes()
    {
        foreach (var dll in new[]
                 {
                     BuildTier1FixtureAssembly(
                         withLdflda: false,
                         withOtherThenThisHelperCalls: true),
                     BuildTier1FixtureAssembly(
                         withLdflda: false,
                         withExternalStaticHelperWrite: true),
                     BuildTier1FixtureAssembly(
                         withLdflda: false,
                         withInterfaceDispatch: true),
                 })
        {
            var ex = Assert.Throws<WeaverException>(
                () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
            Assert.Contains("before native field storage is attached", ex.Message);
            Assert.Null(Weaver.Inspect(dll));
        }
    }

    [Fact]
    public void Tier1_weave_rejects_immediate_delegate_but_preserves_deferred_delegate()
    {
        var immediate = BuildTier1FixtureAssembly(withLdflda: false, withImmediateDelegate: true);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(immediate, ReferencePaths)));
        Assert.Contains("before native field storage is attached", ex.Message);

        var deferred = BuildTier1FixtureAssembly(withLdflda: false, withDeferredDelegate: true);
        Weaver.Run(new WeaveOptions(deferred, ReferencePaths));
        using var woven = AssemblyDefinition.ReadAssembly(deferred);
        var mover = woven.MainModule.GetType(MoverFqn);
        var callback = mover.Methods.Single(method => method.Name.Contains("b__", StringComparison.Ordinal));
        Assert.Equal(1, CountCalls(callback.Body.Instructions, "set_Speed"));
    }

    // ------------------------------------------------------------------
    // Tier-2 reference weave: asset / node / component GUID-slot properties
    // ------------------------------------------------------------------

    private const string RefMoverFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefMover";

    [Fact]
    public void Tier2_weave_rewrites_reference_fields_to_blob_properties()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefMoverFqn);

        // Each reference field was removed and replaced by a same-named property.
        foreach (var fieldName in new[] { "AssetField", "NodeField", "CameraField" })
        {
            Assert.DoesNotContain(type.Fields, f => f.Name == fieldName);
            var property = Assert.Single(type.Properties, p => p.Name == fieldName);
            Assert.NotNull(property.GetMethod);
            Assert.NotNull(property.SetMethod);
        }

        // Each accessor routes through the matching typed reference helper — asset
        // through AssetRef, node through World.TryGetNode, component through TryGet —
        // and never through the value-field Unsafe.Read/WriteUnaligned path.
        var asset = type.Properties.Single(p => p.Name == "AssetField");
        Assert.Equal(1, CountCalls(asset.GetMethod.Body.Instructions, "ReadAssetRefField"));
        Assert.Equal(1, CountCalls(asset.SetMethod.Body.Instructions, "WriteAssetRefField"));

        var node = type.Properties.Single(p => p.Name == "NodeField");
        Assert.Equal(1, CountCalls(node.GetMethod.Body.Instructions, "ReadNodeRefField"));
        Assert.Equal(1, CountCalls(node.SetMethod.Body.Instructions, "WriteNodeRefField"));

        var camera = type.Properties.Single(p => p.Name == "CameraField");
        Assert.Equal(1, CountCalls(camera.GetMethod.Body.Instructions, "ReadComponentRefField"));
        Assert.Equal(1, CountCalls(camera.SetMethod.Body.Instructions, "WriteComponentRefField"));

        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));

        // The constructor's reference field-initializer store was discarded like any
        // woven field: the blob is authoritative and not attached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);

        // The per-type woven table records name:offset:size:tag for all three, in
        // offset order, with the 16-byte GUID-slot size and the ref tags (17/18).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal(
            "1:AssetField:0:16:17;2:NodeField:16:16:18;3:CameraField:32:16:18",
            (string)attribute.ConstructorArguments[2].Value);
    }
}
