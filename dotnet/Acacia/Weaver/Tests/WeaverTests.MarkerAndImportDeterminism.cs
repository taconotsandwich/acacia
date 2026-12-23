using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Shared;
using Acacia.Weaver.Passes;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    // ------------------------------------------------------------------
    // Self-defined marker (engine weaving itself)
    // ------------------------------------------------------------------
    //
    // The engine assembly is woven at engine-build time. Unlike a game assembly,
    // the marker type lives IN the module being rewritten (Acacia.Engine defines
    // AcaciaWeavedAttribute), and there is no external Acacia.Engine reference to
    // resolve because the engine does not reference itself. These tests synthesize
    // an assembly named "Acacia.Engine" that defines the marker type itself — no
    // engine reference on the input path — and assert the self-defined weave path.

    /// Reference paths WITHOUT Acacia.Engine: the self-defined weave must resolve
    /// the marker from the module itself, proving no external engine reference is
    /// consulted. Only the framework directory is seeded (for incidental reads).
    private static IReadOnlyList<string> FrameworkOnlyReferencePaths =>
        new[] { Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll") };

    [Fact]
    public void Weave_self_defined_marker_injects_once_and_is_idempotent()
    {
        var dll = BuildSelfDefinedAssembly();

        Assert.Null(Weaver.Inspect(dll));

        var first = Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);
        Assert.Equal(Weaver.Version, first.Version);
        Assert.Contains("marker", first.AppliedPasses);
        Assert.Equal(Weaver.Version, Weaver.Inspect(dll));

        // Re-weaving an already-woven self-defining assembly is a no-op.
        var second = Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);
        Assert.Equal(Weaver.Version, second.Version);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);

        // Exactly one marker, and its constructor's declaring type is defined in
        // THIS module (the self-defined path) — never imported from an external
        // Acacia.Engine reference, of which there is none.
        var markers = assembly
            .CustomAttributes.Where(a => a.AttributeType.FullName == MarkerPass.MarkerFullName)
            .ToList();
        Assert.Single(markers);
        var declaring = markers[0].Constructor.DeclaringType.Resolve();
        Assert.NotNull(declaring);
        Assert.Same(assembly.MainModule, declaring!.Module);
        Assert.DoesNotContain(assembly.MainModule.AssemblyReferences, reference => reference.Name == "Acacia.Engine");
    }

    [Fact]
    public void Weave_self_defined_marker_preserves_sequence_points()
    {
        var dll = BuildSelfDefinedAssembly();

        var before = ReadSymbolShape(dll);
        Assert.True(before.SequencePoints > 0, "self-defined fixture should ship sequence points");
        Assert.True(before.Documents > 0, "self-defined fixture should ship a source document");

        Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));

        var after = ReadSymbolShape(dll);
        Assert.Equal(before.SequencePoints, after.SequencePoints);
        Assert.Equal(before.Documents, after.Documents);
    }

    [Fact]
    public void Weave_self_defined_marker_is_deterministic_across_runs()
    {
        // Weave a fresh copy of the same synthesized assembly at one fixed path
        // twice, a clock second apart; the byte images must match (MVID and PE
        // timestamp preserved, no wall-clock stamp).
        var dir = ScratchDirectory.Create("acacia-weaver-self-det-");
        var dll = Path.Combine(dir, "Acacia.Engine.dll");

        var first = WeaveFreshSelfDefinedAt(dll);
        WaitForTheNextClockSecond();
        var second = WeaveFreshSelfDefinedAt(dll);

        Assert.Equal(first.Dll, second.Dll);
        Assert.Equal(first.Pdb, second.Pdb);
    }

    private static (byte[] Dll, byte[]? Pdb) WeaveFreshSelfDefinedAt(string dll)
    {
        var pdb = Path.ChangeExtension(dll, ".pdb");
        File.Delete(dll);
        File.Delete(pdb);
        WriteSelfDefinedAssembly(dll);
        Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }

    /// The PE header and the portable PDB id carry the module timestamp in whole
    /// seconds, so two writes inside one second cannot show a wall-clock stamp.
    private static void WaitForTheNextClockSecond()
    {
        long start = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        while (DateTimeOffset.UtcNow.ToUnixTimeSeconds() == start)
        {
            Thread.Sleep(10);
        }
    }

    private static string BuildSelfDefinedAssembly()
    {
        var dir = ScratchDirectory.Create("acacia-weaver-self-");
        var dll = Path.Combine(dir, "Acacia.Engine.dll");
        WriteSelfDefinedAssembly(dll);
        return dll;
    }

    private const uint SelfDefinedTimestamp = 0x5F5E1000;

    /// Synthesize an assembly named "Acacia.Engine" that DEFINES
    /// Acacia.Engine.CompilerServices.AcaciaWeavedAttribute itself (a single-int-arg attribute) and
    /// a method carrying sequence points, then write it with a portable PDB. This
    /// mirrors the real engine assembly's self-defined marker: the type lives in
    /// the module, and the module carries no Acacia.Engine reference. A fixed MVID,
    /// timestamp and document path keep the write reproducible for the determinism
    /// test; Cecil otherwise stamps the module with the wall clock.
    private static void WriteSelfDefinedAssembly(string dll)
    {
        var name = new AssemblyNameDefinition("Acacia.Engine", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name,
            "Acacia.Engine",
            new ModuleParameters { Kind = ModuleKind.Dll, Timestamp = SelfDefinedTimestamp }
        );
        var module = assembly.MainModule;
        module.Mvid = new Guid("1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809");

        var attributeBase = module.ImportReference(typeof(Attribute));
        var attributeType = new TypeDefinition(
            "Acacia.Engine.CompilerServices",
            "AcaciaWeavedAttribute",
            TypeAttributes.Public | TypeAttributes.Sealed,
            attributeBase
        );
        module.Types.Add(attributeType);

        var baseCtor = module.ImportReference(
            typeof(Attribute).GetConstructor(
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
                binder: null,
                Type.EmptyTypes,
                modifiers: null
            )
        );
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        ctor.Parameters.Add(new ParameterDefinition("version", ParameterAttributes.None, module.TypeSystem.Int32));
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, baseCtor);
        ctorIl.Emit(OpCodes.Ret);
        attributeType.Methods.Add(ctor);

        // A type with a multi-statement method so the portable PDB has real
        // sequence points to compare before and after the weave.
        var workerType = new TypeDefinition(
            "Acacia.Engine.SelfWeave",
            "Worker",
            TypeAttributes.Public | TypeAttributes.Class,
            module.TypeSystem.Object
        );
        module.Types.Add(workerType);
        var method = new MethodDefinition("Add", MethodAttributes.Public, module.TypeSystem.Int32);
        method.Parameters.Add(new ParameterDefinition("a", ParameterAttributes.None, module.TypeSystem.Int32));
        method.Parameters.Add(new ParameterDefinition("b", ParameterAttributes.None, module.TypeSystem.Int32));
        var il = method.Body.GetILProcessor();
        var loadA = il.Create(OpCodes.Ldarg_1);
        var ret = il.Create(OpCodes.Ret);
        il.Append(loadA);
        il.Emit(OpCodes.Ldarg_2);
        il.Emit(OpCodes.Add);
        il.Append(ret);
        workerType.Methods.Add(method);

        var document = new Document("SelfWeave.cs")
        {
            Language = DocumentLanguage.CSharp,
            LanguageVendor = DocumentLanguageVendor.Microsoft,
            Type = DocumentType.Text,
        };
        method.DebugInformation.SequencePoints.Add(
            new SequencePoint(loadA, document)
            {
                StartLine = 10,
                StartColumn = 9,
                EndLine = 10,
                EndColumn = 25,
            }
        );
        method.DebugInformation.SequencePoints.Add(
            new SequencePoint(ret, document)
            {
                StartLine = 11,
                StartColumn = 9,
                EndLine = 11,
                EndColumn = 18,
            }
        );

        assembly.Write(
            dll,
            new WriterParameters { WriteSymbols = true, SymbolWriterProvider = new PortablePdbWriterProvider() }
        );
    }

    // ------------------------------------------------------------------
    // Import weave: synthesized facade + registration
    // ------------------------------------------------------------------
    //
    // The compiled TestFixtures.dll is the exact shape of a prebuilt vendor game
    // library: it references Acacia.Engine and contains concrete AcaciaScript
    // subclasses (ImportScriptFixtures.cs), but the source generator never ran
    // over it, so it has no AcaciaGeneratedModule facade and no registration. The
    // import weave must synthesize both.

    private const string PlayerFqn = "Acacia.Weaver.TestFixtures.ImportedPlayerController";
    private const string SpinnerFqn = "Acacia.Weaver.TestFixtures.ImportedSpinner";
    private const string RequiredComponentFqn = "Acacia.Weaver.TestFixtures.SampleRequiredComponent";

    private static ulong TypeIdOf(string fqn) => XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fqn));

    [Fact]
    public void XxHash64_matches_reference_vectors()
    {
        // Pin the weaver's duplicated xxHash against the source generator's known
        // vectors; the facade namespace and typeIds depend on byte-for-byte parity.
        Assert.Equal(0xEF46DB3751D8E999UL, XxHash64.Hash(Array.Empty<byte>()));
        Assert.Equal(0xD24EC4F1A98C6E5BUL, XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes("a")));
    }

    [Theory]
    [InlineData("TestFixtures")]
    [InlineData("GameAssembly")]
    [InlineData("Vendor.Physics")]
    [InlineData("123-weird.name")]
    [InlineData("")]
    public void Import_facade_namespace_matches_generator_formula(string name)
    {
        // Independent reproduction of BehaviourRegistrationGenerator.ModuleFacadeNamespace
        // / SanitizeNamespaceSegment. The weaver's helper must land in the exact
        // namespace the entry generator scans for.
        string effective = string.IsNullOrEmpty(name) ? "GameAssembly" : name;
        var sanitized = new System.Text.StringBuilder(effective.Length);
        foreach (char c in effective)
        {
            sanitized.Append(char.IsLetterOrDigit(c) || c == '_' ? c : '_');
        }
        if (sanitized.Length == 0 || char.IsDigit(sanitized[0]))
        {
            sanitized.Insert(0, '_');
        }
        ulong hash = XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(effective));
        string suffix = ((uint)hash).ToString("x8", System.Globalization.CultureInfo.InvariantCulture);
        string expected = $"Acacia.Generated.Modules.{sanitized}_{suffix}";

        Assert.Equal(expected, GeneratedTypeNaming.ModuleFacadeNamespace(name));
    }

    [Fact]
    public void Import_synthesizes_public_facade_in_generator_namespace()
    {
        var dll = StageFixture();

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        Assert.Contains("import-facade", result.AppliedPasses);
        Assert.Contains("marker", result.AppliedPasses);
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        Assert.Equal(2, shipped.TypeFingerprints.Count);
        Assert.All(shipped.TypeFingerprints, fingerprint => Assert.NotEqual(0UL, fingerprint.LayoutFingerprint));
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([shipped]);
        Assert.Equal(2, artifacts.TypeFingerprints.Count);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = GeneratedTypeNaming.ModuleFacadeNamespace("TestFixtures");
        var facade = assembly.MainModule.Types.SingleOrDefault(t =>
            t.Name == GeneratedTypeNaming.ModuleFacadeTypeName && t.Namespace == expectedNs
        );
        Assert.NotNull(facade);
        Assert.True(facade!.IsPublic, "facade must be public for the entry generator to see it");
        Assert.True(facade.IsAbstract && facade.IsSealed, "facade must be a static class");

        foreach (
            var method in new[]
            {
                "RegisterScriptsForNativeHost",
                "RegisterScriptFactoriesManagedOnly",
                "RegisterData",
                "RegisterSerializers",
            }
        )
        {
            var m = facade.Methods.SingleOrDefault(x => x.Name == method);
            Assert.True(m is { IsPublic: true, IsStatic: true }, $"missing public static {method}");
        }
    }

    [Fact]
    public void Import_rejects_generatorless_data_assets_before_marking()
    {
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            AssemblyNameReference engine = assembly.MainModule.AssemblyReferences.Single(reference =>
                reference.Name == "Acacia.Engine"
            );
            var dataBase = new TypeReference("Acacia.Engine", "AcaciaDataAsset", assembly.MainModule, engine);
            assembly.MainModule.Types.Add(
                new TypeDefinition(
                    "Imported",
                    "UnsupportedData",
                    TypeAttributes.Class | TypeAttributes.Public,
                    dataBase
                )
            );
            assembly.Write(dll);
        }
        File.Delete(Path.ChangeExtension(dll, ".pdb"));

        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT002", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Import_rejects_nested_generatorless_data_assets_before_marking()
    {
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            ModuleDefinition module = assembly.MainModule;
            AssemblyNameReference engine = module.AssemblyReferences.Single(reference =>
                reference.Name == "Acacia.Engine"
            );
            var dataBase = new TypeReference("Acacia.Engine", "AcaciaDataAsset", module, engine);
            var host = new TypeDefinition(
                "Imported",
                "NestedDataHost",
                TypeAttributes.Class | TypeAttributes.Public,
                module.TypeSystem.Object
            );
            host.NestedTypes.Add(
                new TypeDefinition(
                    string.Empty,
                    "UnsupportedNestedData",
                    TypeAttributes.Class | TypeAttributes.NestedPublic,
                    dataBase
                )
            );
            module.Types.Add(host);
            assembly.Write(dll);
        }
        File.Delete(Path.ChangeExtension(dll, ".pdb"));

        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT002", error.Message, StringComparison.Ordinal);
        Assert.Contains("AcaciaDataAsset", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Import_metadata_preserves_dimensions_and_required_descriptors()
    {
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            AddDimensionScript(assembly.MainModule, "Imported.Script2D", "AcaciaScript2D");
            AddDimensionScript(assembly.MainModule, "Imported.Script3D", "AcaciaScript3D");
            foreach (
                (string name, string icon) in new[]
                {
                    ("Imported.Script2D", Acacia.Engine.EditorIcons.Camera),
                    ("Imported.Script3D", "assets/icons/imported.png"),
                }
            )
            {
                var attribute = new CustomAttribute(
                    assembly.MainModule.ImportReference(
                        typeof(Acacia.Engine.IconAttribute).GetConstructor(new[] { typeof(string) })!
                    )
                );
                attribute.ConstructorArguments.Add(
                    new CustomAttributeArgument(assembly.MainModule.TypeSystem.String, icon)
                );
                assembly.MainModule.Types.Single(type => type.FullName == name).CustomAttributes.Add(attribute);
            }
            assembly.Write(dll);
        }
        File.Delete(Path.ChangeExtension(dll, ".pdb"));

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);

        using JsonDocument behavior = JsonDocument.Parse(shipped.BehaviorManifestJson);
        Dictionary<string, string> dimensions = behavior
            .RootElement.GetProperty("behaviors")
            .EnumerateArray()
            .ToDictionary(
                row => row.GetProperty("fullName").GetString()!,
                row => row.GetProperty("dimension").GetString()!,
                StringComparer.Ordinal
            );
        Assert.Equal("2d", dimensions["Imported.Script2D"]);
        Assert.Equal("3d", dimensions["Imported.Script3D"]);
        Assert.Equal("general", dimensions[PlayerFqn]);
        using JsonDocument descriptors = JsonDocument.Parse(shipped.DescriptorManifestJson);
        Dictionary<string, string> icons = descriptors
            .RootElement.GetProperty("components")
            .EnumerateArray()
            .ToDictionary(
                row => row.GetProperty("key").GetString()!,
                row => row.GetProperty("icon").GetString()!,
                StringComparer.Ordinal
            );
        Assert.Equal(Acacia.Engine.EditorIcons.Camera, icons["script://GameAssembly/Imported.Script2D"]);
        Assert.Equal("assets/icons/imported.png", icons["script://GameAssembly/Imported.Script3D"]);
        Assert.Equal(Acacia.Engine.EditorIcons.Script, icons["script://GameAssembly/" + PlayerFqn]);
        Assert.Contains(
            "acacia.component.SampleRequiredComponent",
            shipped.DescriptorManifestJson,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "script://GameAssembly/" + SpinnerFqn,
            shipped.DescriptorManifestJson,
            StringComparison.Ordinal
        );
    }

    private static void AddDimensionScript(ModuleDefinition module, string fullName, string baseName)
    {
        int separator = fullName.LastIndexOf('.');
        string typeNamespace = fullName[..separator];
        string typeName = fullName[(separator + 1)..];
        AssemblyNameReference engine = module.AssemblyReferences.Single(reference => reference.Name == "Acacia.Engine");
        var baseType = new TypeReference("Acacia.Engine", baseName, module, engine);
        var type = new TypeDefinition(typeNamespace, typeName, TypeAttributes.Class | TypeAttributes.Public, baseType);
        var constructor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        var baseConstructor = new MethodReference(".ctor", module.TypeSystem.Void, baseType) { HasThis = true };
        ILProcessor il = constructor.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, baseConstructor);
        il.Emit(OpCodes.Ret);
        type.Methods.Add(constructor);
        module.Types.Add(type);
    }

    [Fact]
    public void Import_registers_scripts_with_expected_scriptruntime_calls()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = GeneratedTypeNaming.ModuleFacadeNamespace("TestFixtures");
        var facade = assembly.MainModule.Types.Single(t =>
            t.Name == GeneratedTypeNaming.ModuleFacadeTypeName && t.Namespace == expectedNs
        );

        var nativeHost = facade.Methods.Single(m => m.Name == "RegisterScriptsForNativeHost").Body.Instructions;
        var managedOnly = facade.Methods.Single(m => m.Name == "RegisterScriptFactoriesManagedOnly").Body.Instructions;

        // Two concrete scripts (ImportedPlayerController, ImportedSpinner); the
        // abstract ImportedScriptBase is excluded, and SampleFixture is not a script.
        Assert.Equal(2, CountCalls(nativeHost, "RegisterScript"));
        Assert.Equal(2, CountCalls(nativeHost, "RegisterManagedScriptFactory"));
        // RegisterScriptsForNativeHost == RegisterAll: it runs the factory loop too.
        Assert.Equal(2, CountCalls(managedOnly, "RegisterManagedScriptFactory"));
        Assert.Equal(0, CountCalls(managedOnly, "RegisterScript"));

        // Attribute-derived registration for ImportedPlayerController:
        // [ExecutionOrder(42)], the required ImportedSpinner script and the
        // required native component, which ImportedSpinner also inherits from
        // ImportedScriptBase. A required native component is named by its
        // descriptor key, never hashed into the script id list.
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptExecutionOrder"));
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptRequiredComponents"));
        Assert.Equal(2, CountCalls(nativeHost, "SetScriptRequiredNativeComponents"));
        Assert.Equal(
            2,
            nativeHost.Count(i =>
                i.OpCode == OpCodes.Ldstr && (string)i.Operand == "acacia.component.SampleRequiredComponent"
            )
        );

        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(PlayerFqn))), "player typeId literal missing");
        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(SpinnerFqn))), "spinner typeId literal missing");
        Assert.False(
            HasLdcI8(nativeHost, unchecked((long)TypeIdOf(RequiredComponentFqn))),
            "a native component must not be hashed as a script"
        );
        Assert.True(HasLdcI4(nativeHost, 42), "execution-order literal 42 missing");

        // The runtime name argument is the fully-qualified type name.
        Assert.Contains(nativeHost, i => i.OpCode == OpCodes.Ldstr && (string)i.Operand == PlayerFqn);
    }

    [Fact]
    public void Import_data_and_serializer_facade_methods_are_documented_noops()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = GeneratedTypeNaming.ModuleFacadeNamespace("TestFixtures");
        var facade = assembly.MainModule.Types.Single(t =>
            t.Name == GeneratedTypeNaming.ModuleFacadeTypeName && t.Namespace == expectedNs
        );

        foreach (var name in new[] { "RegisterData", "RegisterSerializers" })
        {
            var body = facade.Methods.Single(m => m.Name == name).Body.Instructions;
            Assert.Single(body);
            Assert.Equal(OpCodes.Ret, body[0].OpCode);
        }
    }

    [Fact]
    public void Import_is_idempotent_no_duplicate_facade()
    {
        var dll = StageFixture();

        var first = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);

        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        Assert.Equal(1, assembly.MainModule.Types.Count(t => t.Name == GeneratedTypeNaming.ModuleFacadeTypeName));
    }

    [Fact]
    public void Import_facade_pass_declines_when_facade_already_present()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        // Re-open the woven module and apply the pass directly, bypassing the
        // marker idempotency guard: it must decline because a facade exists.
        var directory = Path.GetDirectoryName(dll)!;
        using var resolver = new WeaverAssemblyResolver(directory, ReferencePaths);
        var readerParameters = new ReaderParameters { InMemory = true, AssemblyResolver = resolver };
        using var assembly = AssemblyDefinition.ReadAssembly(dll, readerParameters);
        var context = new WeaveContext(assembly.MainModule, Weaver.Version);

        Assert.False(new ImportFacadePass().Apply(context));
    }

    [Fact]
    public void Import_weave_is_deterministic_across_runs()
    {
        var dir = ScratchDirectory.Create("acacia-weaver-import-det-");
        var dll = Path.Combine(dir, "TestFixtures.dll");
        var pdb = Path.Combine(dir, "TestFixtures.pdb");

        var first = ImportWeaveFreshCopyAt(dll, pdb);
        var second = ImportWeaveFreshCopyAt(dll, pdb);

        Assert.Equal(first.Dll, second.Dll);
        Assert.Equal(first.Pdb, second.Pdb);
    }

    private static (byte[] Dll, byte[]? Pdb) ImportWeaveFreshCopyAt(string dll, string pdb)
    {
        File.Delete(dll);
        File.Delete(pdb);
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, pdb);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }
}
