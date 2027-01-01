using System.Runtime.InteropServices;
using Acacia.Shared;
using Acacia.Weaver.Passes;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class ImportSafetyTests
{
    private const string PlayerFqn = "Acacia.Weaver.TestFixtures.ImportedPlayerController";

    private static string FixtureDll => Path.Combine(AppContext.BaseDirectory, "TestFixtures.dll");

    private static string FixturePdb => Path.Combine(AppContext.BaseDirectory, "TestFixtures.pdb");

    private static IReadOnlyList<string> ReferencePaths =>
        new[]
        {
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll"),
        };

    [Fact]
    public void Weave_rejects_a_marker_from_a_different_weaver_version()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        const int unsupported = Weaver.Version + 1;
        RewriteMarkerVersion(dll, unsupported);

        var error = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains(
            $"{MarkerPass.MarkerFullName}: unsupported version {unsupported}; expected {Weaver.Version}.",
            error.Message
        );
    }

    [Fact]
    public void Import_rejects_serialized_fields_instead_of_shipping_facade_only_support()
    {
        var dll = StageFixtureWithSerializedField();

        var error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT001", error.Message);
        Assert.Contains("UnsupportedState", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Import_ignores_a_foreign_same_name_script_base()
    {
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            ModuleDefinition module = assembly.MainModule;
            TypeDefinition foreignBase = AddConstructibleType(
                module,
                "Foreign",
                "AcaciaScript",
                module.TypeSystem.Object,
                module.ImportReference(typeof(object).GetConstructor(Type.EmptyTypes)!)
            );
            module.Types.Add(foreignBase);
            TypeDefinition foreignScript = AddConstructibleType(
                module,
                "Foreign",
                "ForeignScript",
                foreignBase,
                foreignBase.Methods.Single(method => method.IsConstructor)
            );
            module.Types.Add(foreignScript);
            WriteWithoutSymbols(assembly, dll);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        Assert.DoesNotContain(shipped.TypeFingerprints, fingerprint => fingerprint.FullName == "Foreign.ForeignScript");
        Assert.Contains(shipped.TypeFingerprints, fingerprint => fingerprint.FullName == PlayerFqn);
    }

    [Fact]
    public void Import_counts_only_exact_engine_callback_interfaces()
    {
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            ModuleDefinition module = assembly.MainModule;
            var foreignInterface = new TypeDefinition(
                "Game",
                "IUpdate",
                TypeAttributes.Interface | TypeAttributes.Abstract | TypeAttributes.Public,
                module.TypeSystem.Object
            );
            AddVoidMethod(
                module,
                foreignInterface,
                "Update",
                MethodAttributes.Public
                    | MethodAttributes.Abstract
                    | MethodAttributes.Virtual
                    | MethodAttributes.NewSlot
            );
            module.Types.Add(foreignInterface);

            TypeReference scriptBase = module.ImportReference(typeof(Acacia.Engine.AcaciaScript));
            MethodReference scriptConstructor = module.ImportReference(
                typeof(Acacia.Engine.AcaciaScript).GetConstructor(
                    System.Reflection.BindingFlags.Instance
                        | System.Reflection.BindingFlags.Public
                        | System.Reflection.BindingFlags.NonPublic,
                    binder: null,
                    Type.EmptyTypes,
                    modifiers: null
                )!
            );
            TypeDefinition foreignScript = AddConstructibleType(
                module,
                "Game",
                "ForeignInterfaceScript",
                scriptBase,
                scriptConstructor
            );
            foreignScript.Interfaces.Add(new InterfaceImplementation(foreignInterface));
            AddVoidMethod(
                module,
                foreignScript,
                "Update",
                MethodAttributes.Public | MethodAttributes.Virtual | MethodAttributes.NewSlot
            );
            module.Types.Add(foreignScript);

            TypeDefinition engineScript = AddConstructibleType(
                module,
                "Game",
                "EngineInterfaceScript",
                scriptBase,
                scriptConstructor
            );
            engineScript.Interfaces.Add(
                new InterfaceImplementation(module.ImportReference(typeof(Acacia.Engine.IUpdate)))
            );
            AddVoidMethod(
                module,
                engineScript,
                "Update",
                MethodAttributes.Public | MethodAttributes.Virtual | MethodAttributes.NewSlot
            );
            module.Types.Add(engineScript);
            WriteWithoutSymbols(assembly, dll);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        using System.Text.Json.JsonDocument behavior = System.Text.Json.JsonDocument.Parse(
            shipped.BehaviorManifestJson
        );
        Dictionary<string, uint> masks = behavior
            .RootElement.GetProperty("behaviors")
            .EnumerateArray()
            .ToDictionary(
                row => row.GetProperty("fullName").GetString()!,
                row => row.GetProperty("callbackMask").GetUInt32(),
                StringComparer.Ordinal
            );
        Assert.Equal(0u, masks["Game.ForeignInterfaceScript"]);
        Assert.Equal(1u << 2, masks["Game.EngineInterfaceScript"]);
        Assert.Equal((1u << 1) | (1u << 2) | (1u << 7), masks[PlayerFqn]);
    }

    [Fact]
    public void Import_ignores_foreign_same_name_engine_attributes()
    {
        const string scriptName = "Game.ForeignAttributeScript";
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            ModuleDefinition module = assembly.MainModule;
            TypeReference scriptBase = module.ImportReference(typeof(Acacia.Engine.AcaciaScript));
            MethodReference scriptConstructor = module.ImportReference(
                typeof(Acacia.Engine.AcaciaScript).GetConstructor(
                    System.Reflection.BindingFlags.Instance
                        | System.Reflection.BindingFlags.Public
                        | System.Reflection.BindingFlags.NonPublic,
                    binder: null,
                    Type.EmptyTypes,
                    modifiers: null
                )!
            );
            TypeDefinition script = AddConstructibleType(
                module,
                "Game",
                "ForeignAttributeScript",
                scriptBase,
                scriptConstructor
            );
            module.Types.Add(script);

            MethodDefinition execution = AddAttributeType(
                module,
                "Game",
                "ExecutionOrderAttribute",
                module.TypeSystem.Int32
            );
            var executionAttribute = new CustomAttribute(execution);
            executionAttribute.ConstructorArguments.Add(new CustomAttributeArgument(module.TypeSystem.Int32, 77));
            script.CustomAttributes.Add(executionAttribute);

            MethodDefinition require = AddAttributeType(
                module,
                "Game",
                "RequireComponentAttribute",
                module.ImportReference(typeof(Type))
            );
            var requireAttribute = new CustomAttribute(require);
            requireAttribute.ConstructorArguments.Add(
                new CustomAttributeArgument(
                    module.ImportReference(typeof(Type)),
                    module.GetType("Acacia.Weaver.TestFixtures.SampleRequiredComponent")
                )
            );
            script.CustomAttributes.Add(requireAttribute);
            MethodDefinition serialize = AddAttributeType(module, "Game", "SerializeFieldAttribute");
            var ignoredField = new FieldDefinition(
                "IgnoredPrivateState",
                FieldAttributes.Private,
                module.TypeSystem.Int32
            );
            ignoredField.CustomAttributes.Add(new CustomAttribute(serialize));
            script.Fields.Add(ignoredField);
            WriteWithoutSymbols(assembly, dll);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        Assert.Contains(shipped.Canonical.ScriptTypes, type => type.FullName == scriptName);
        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition facade = woven
            .MainModule.GetTypes()
            .Single(type => type.Name == GeneratedTypeNaming.ModuleFacadeTypeName);
        MethodDefinition registration = facade.Methods.Single(method => method.Name == "RegisterScriptsForNativeHost");
        Assert.Equal(1, CountCalls(registration, "SetScriptExecutionOrder"));
        Assert.Equal(1, CountCalls(registration, "SetScriptRequiredComponents"));
        Assert.Equal(2, CountCalls(registration, "SetScriptRequiredNativeComponents"));
        Assert.Contains(registration.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldc_I4 && instruction.Operand is int value && value == 42
        );
        Assert.DoesNotContain(registration.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldc_I4 && instruction.Operand is int value && value == 77
        );
    }

    [Fact]
    public void Import_honors_exact_engine_serialize_attribute()
    {
        string serialized = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(serialized, new ReaderParameters { InMemory = true }))
        {
            ModuleDefinition module = assembly.MainModule;
            TypeDefinition script = module.Types.Single(type => type.FullName == PlayerFqn);
            var field = new FieldDefinition("PrivateSerializedState", FieldAttributes.Private, module.TypeSystem.Int32);
            field.CustomAttributes.Add(
                new CustomAttribute(
                    module.ImportReference(
                        typeof(Acacia.Engine.SerializeFieldAttribute).GetConstructor(Type.EmptyTypes)!
                    )
                )
            );
            script.Fields.Add(field);
            WriteWithoutSymbols(assembly, serialized);
        }
        WeaverException serializedError = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(serialized, ReferencePaths, Import: true))
        );
        Assert.Contains("ACACIAIMPORT001", serializedError.Message, StringComparison.Ordinal);
        Assert.Contains("PrivateSerializedState", serializedError.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Import_does_not_trust_a_foreign_system_nonserialized_attribute()
    {
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            ModuleDefinition module = assembly.MainModule;
            TypeDefinition script = module.Types.Single(type => type.FullName == PlayerFqn);
            MethodDefinition foreignNonSerialized = AddAttributeType(module, "System", "NonSerializedAttribute");
            var field = new FieldDefinition("StillSerialized", FieldAttributes.Public, module.TypeSystem.Int32);
            field.CustomAttributes.Add(new CustomAttribute(foreignNonSerialized));
            script.Fields.Add(field);
            WriteWithoutSymbols(assembly, dll);
        }

        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT001", error.Message, StringComparison.Ordinal);
        Assert.Contains("StillSerialized", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Import_accepts_a_public_nonserialized_field()
    {
        string dll = StageFixture();
        using (var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true }))
        {
            ModuleDefinition module = assembly.MainModule;
            TypeDefinition script = module.Types.Single(type => type.FullName == PlayerFqn);
            var field = new FieldDefinition("IgnoredRuntimeState", FieldAttributes.Public, module.TypeSystem.Int32);
            field.CustomAttributes.Add(
                new CustomAttribute(
                    module.ImportReference(typeof(NonSerializedAttribute).GetConstructor(Type.EmptyTypes)!)
                )
            );
            script.Fields.Add(field);
            File.Delete(Path.ChangeExtension(dll, ".pdb"));
            assembly.Write(dll);
        }

        WeaveResult result = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        Assert.All(shipped.Canonical.ScriptTypes, type => Assert.Equal(string.Empty, type.WovenFieldTable));
        using var woven = AssemblyDefinition.ReadAssembly(dll);
        AssertFieldlessLayoutOverride(woven.MainModule.Types.Single(type => type.FullName == PlayerFqn));
    }

    [Fact]
    public void Import_writes_the_fieldless_layout_override_for_nested_scripts()
    {
        string dll = StageFixtureWithNestedScript(TypeAttributes.NestedPublic);

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition nestedScript = woven
            .MainModule.GetTypes()
            .Single(type => type.FullName == "Imported.NestedScriptHost/NestedScript");
        AssertFieldlessLayoutOverride(nestedScript);
        const string canonicalName = "Imported.NestedScriptHost.NestedScript";
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(dll);
        Assert.Contains(shipped.TypeFingerprints, fingerprint => fingerprint.FullName == canonicalName);
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Compile([dll]);
        Assert.Contains(canonicalName, artifacts.BehaviorManifest, StringComparison.Ordinal);
        Assert.Contains(
            "script://GameAssembly/" + canonicalName,
            artifacts.DescriptorManifest,
            StringComparison.Ordinal
        );
        Assert.DoesNotContain("NestedScriptHost/NestedScript", artifacts.BehaviorManifest, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(TypeAttributes.NestedPrivate)]
    [InlineData(TypeAttributes.NestedFamily)]
    [InlineData(TypeAttributes.NestedFamANDAssem)]
    public void Import_rejects_nested_script_types_inaccessible_to_the_facade(TypeAttributes accessibility)
    {
        string dll = StageFixtureWithNestedScript(accessibility);

        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT003", error.Message, StringComparison.Ordinal);
        Assert.Contains("NestedScript", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Theory]
    [InlineData(MethodAttributes.Private)]
    [InlineData(MethodAttributes.Family)]
    [InlineData(MethodAttributes.FamANDAssem)]
    public void Import_rejects_parameterless_constructors_inaccessible_to_the_facade(MethodAttributes accessibility)
    {
        string dll = StageFixtureWithConstructorAccessibility(accessibility);

        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT003", error.Message, StringComparison.Ordinal);
        Assert.Contains(PlayerFqn, error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Theory]
    [InlineData(MethodAttributes.Assembly)]
    [InlineData(MethodAttributes.FamORAssem)]
    public void Import_accepts_parameterless_constructors_callable_from_the_facade(MethodAttributes accessibility)
    {
        string dll = StageFixtureWithConstructorAccessibility(accessibility);

        WeaveResult result = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        Assert.Equal(Weaver.Version, Weaver.Inspect(dll));
    }

    [Fact]
    public void Import_batch_reweaves_a_stale_marker_in_the_v1_cache()
    {
        var staged = StageFixture();
        var cacheDir = ScratchDirectory.Create("acacia-import-stale-");
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");
        var metadataOut = Path.Combine(cacheDir, "metadata.txt");
        var options = new ImportBatchOptions(
            new[] { staged },
            ReferencePaths,
            cacheDir,
            originalsOut,
            wovensOut,
            metadataOut
        );

        ImportBatch.Run(options);
        var woven = Assert.Single(NonEmptyLines(wovensOut));
        Assert.Contains($"v{Weaver.Version}-", Path.GetFileName(Path.GetDirectoryName(woven)!));
        Assert.Matches(
            $"^v{Weaver.Version}-[0-9a-f]{{64}}-[0-9a-f]{{64}}$",
            Path.GetFileName(Path.GetDirectoryName(woven)!)
        );
        RewriteMarkerVersion(woven, Weaver.Version + 1);

        ImportBatch.Run(options);

        Assert.Equal(Weaver.Version, Weaver.Inspect(woven));
        Assert.Equal(woven, Assert.Single(NonEmptyLines(wovensOut)));
    }

    [Fact]
    public void Import_batch_rebuilds_a_cache_entry_with_the_wrong_module_identity()
    {
        string staged = StageFixture();
        string cacheDir = ScratchDirectory.Create("acacia-import-cache-identity-");
        string originalsOut = Path.Combine(cacheDir, "originals.txt");
        string wovensOut = Path.Combine(cacheDir, "wovens.txt");
        var options = new ImportBatchOptions(
            [staged],
            ReferencePaths,
            cacheDir,
            originalsOut,
            wovensOut,
            Path.Combine(cacheDir, "metadata.txt")
        );
        ImportBatch.Run(options);
        string woven = Assert.Single(NonEmptyLines(wovensOut));

        using (var assembly = AssemblyDefinition.ReadAssembly(woven, new ReaderParameters { InMemory = true }))
        {
            assembly.MainModule.Mvid = Guid.NewGuid();
            File.Delete(Path.ChangeExtension(woven, ".pdb"));
            assembly.Write(woven);
        }

        ImportBatch.Run(options);

        using AssemblyDefinition original = AssemblyDefinition.ReadAssembly(staged);
        using AssemblyDefinition repaired = AssemblyDefinition.ReadAssembly(woven);
        Assert.Equal(original.MainModule.Mvid, repaired.MainModule.Mvid);
        Assert.Equal(Weaver.Version, Weaver.Inspect(woven));
    }

    [Fact]
    public void Import_batch_cache_identity_changes_when_a_resolver_input_changes()
    {
        string staged = StageFixture();
        string dependencyDirectory = ScratchDirectory.Create("acacia-import-dependency-");
        string engineCopy = Path.Combine(dependencyDirectory, "Acacia.Engine.dll");
        File.Copy(ReferencePaths[0], engineCopy);
        IReadOnlyList<string> references = [engineCopy, ReferencePaths[1]];
        string cacheDir = ScratchDirectory.Create("acacia-import-dependency-cache-");
        string wovensOut = Path.Combine(cacheDir, "wovens.txt");
        var options = new ImportBatchOptions(
            [staged],
            references,
            cacheDir,
            Path.Combine(cacheDir, "originals.txt"),
            wovensOut,
            Path.Combine(cacheDir, "metadata.txt")
        );

        ImportBatch.Run(options);
        string firstWoven = Assert.Single(NonEmptyLines(wovensOut));
        using (var engine = AssemblyDefinition.ReadAssembly(engineCopy, new ReaderParameters { InMemory = true }))
        {
            engine.MainModule.Mvid = Guid.NewGuid();
            engine.Write(engineCopy);
        }

        ImportBatch.Run(options);

        string secondWoven = Assert.Single(NonEmptyLines(wovensOut));
        Assert.NotEqual(firstWoven, secondWoven);
        Assert.NotEqual(
            Path.GetFileName(Path.GetDirectoryName(firstWoven)!),
            Path.GetFileName(Path.GetDirectoryName(secondWoven)!)
        );
        Assert.Equal(Weaver.Version, Weaver.Inspect(secondWoven));
    }
}
