using Acacia.Shared;
using Acacia.Weaver.Passes;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCompiler;

namespace Acacia.Weaver.Tests;

public sealed partial class ImportSafetyTests
{
    [Fact]
    public void Import_batch_validates_an_unmarked_script_assembly_with_an_existing_facade()
    {
        var staged = StageFixtureWithSerializedField(addExistingFacade: true);
        var cacheDir = ScratchDirectory.Create("acacia-import-existing-facade-");
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        var error = Assert.Throws<WeaverException>(() =>
            ImportBatch.Run(
                new ImportBatchOptions(
                    new[] { staged },
                    ReferencePaths,
                    cacheDir,
                    originalsOut,
                    wovensOut,
                    Path.Combine(cacheDir, "metadata.txt")
                )
            )
        );

        Assert.Contains("ACACIAIMPORT001", error.Message);
        Assert.Contains("UnsupportedState", error.Message);
        Assert.Null(Weaver.Inspect(staged));
    }

    [Fact]
    public void Import_batch_preserves_fieldless_existing_facade_registration()
    {
        var staged = StageFixtureWithExistingFacade();
        var cacheDir = ScratchDirectory.Create("acacia-import-fieldless-facade-");
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        ImportBatch.Run(
            new ImportBatchOptions(
                new[] { staged },
                ReferencePaths,
                cacheDir,
                originalsOut,
                wovensOut,
                Path.Combine(cacheDir, "metadata.txt")
            )
        );

        var woven = Assert.Single(NonEmptyLines(wovensOut));
        Assert.Equal(Weaver.Version, Weaver.Inspect(woven));
        using var assembly = AssemblyDefinition.ReadAssembly(woven);
        var facade = Assert.Single(assembly.MainModule.Types, t => t.Name == GeneratedTypeNaming.ModuleFacadeTypeName);
        Assert.Contains(facade.Methods, m => m.Name == "RegistrationSentinel");
    }

    [Theory]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void Import_batch_rejects_generatorless_pure_data_assemblies(bool nested, bool isAbstract)
    {
        string staged = CreatePureDataAssembly(nested, isAbstract);
        string cacheDir = ScratchDirectory.Create("acacia-import-pure-data-cache-");

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ImportBatch.Run(
                new ImportBatchOptions(
                    [staged],
                    ReferencePaths,
                    cacheDir,
                    Path.Combine(cacheDir, "originals.txt"),
                    Path.Combine(cacheDir, "wovens.txt"),
                    Path.Combine(cacheDir, "metadata.txt")
                )
            )
        );

        Assert.Contains("ACACIAIMPORT002", error.Message, StringComparison.Ordinal);
        Assert.Contains("AcaciaDataAsset", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Import_rejects_a_generatorless_pure_data_assembly_without_batch_classification()
    {
        string staged = CreatePureDataAssembly(nested: true, isAbstract: true);

        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(staged, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT002", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(staged));
    }

    [Fact]
    public void Import_batch_rejects_generated_data_metadata_without_a_public_facade()
    {
        string staged = CreateGeneratedDataOnlyAssembly(includeFacade: false);
        string cacheDir = ScratchDirectory.Create("acacia-import-generated-data-cache-");

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ImportBatch.Run(
                new ImportBatchOptions(
                    [staged],
                    ReferencePaths,
                    cacheDir,
                    Path.Combine(cacheDir, "originals.txt"),
                    Path.Combine(cacheDir, "wovens.txt"),
                    Path.Combine(cacheDir, "metadata.txt")
                )
            )
        );

        Assert.Contains("ACACIAIMPORT004", error.Message, StringComparison.Ordinal);
        Assert.Contains("AcaciaGeneratedModule", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(staged));
    }

    [Fact]
    public void Import_rejects_generated_data_metadata_without_a_public_facade_directly()
    {
        string staged = CreateGeneratedDataOnlyAssembly(includeFacade: false);

        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(staged, ReferencePaths, Import: true))
        );

        Assert.Contains("ACACIAIMPORT004", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(staged));
    }

    [Fact]
    public void Import_batch_accepts_generated_data_metadata_with_a_public_facade()
    {
        string staged = CreateGeneratedDataOnlyAssembly(includeFacade: true);
        string cacheDir = ScratchDirectory.Create("acacia-import-generated-data-facade-");
        string wovensOut = Path.Combine(cacheDir, "wovens.txt");
        string metadataOut = Path.Combine(cacheDir, "metadata.txt");

        ImportBatch.Run(
            new ImportBatchOptions(
                [staged],
                ReferencePaths,
                cacheDir,
                Path.Combine(cacheDir, "originals.txt"),
                wovensOut,
                metadataOut
            )
        );

        string woven = Assert.Single(NonEmptyLines(wovensOut));
        Assert.Equal(woven, Assert.Single(NonEmptyLines(metadataOut)));
        ShippedAssemblyMetadata shipped = ShippedMetadataCompiler.Extract(woven);
        Assert.Contains("Imported.OnlyData", shipped.DataManifestJson, StringComparison.Ordinal);
    }

    [Fact]
    public void Import_batch_excludes_first_party_editor_assembly_with_generated_data()
    {
        string staged = CreateGeneratedDataOnlyAssembly(includeFacade: false, assemblyName: "Acacia.Editor");
        string cacheDir = ScratchDirectory.Create("acacia-import-first-party-editor-");
        string originalsOut = Path.Combine(cacheDir, "originals.txt");
        string wovensOut = Path.Combine(cacheDir, "wovens.txt");
        string metadataOut = Path.Combine(cacheDir, "metadata.txt");

        ImportBatch.Run(
            new ImportBatchOptions([staged], ReferencePaths, cacheDir, originalsOut, wovensOut, metadataOut)
        );

        Assert.Empty(NonEmptyLines(originalsOut));
        Assert.Empty(NonEmptyLines(wovensOut));
        Assert.Empty(NonEmptyLines(metadataOut));
    }

    private static string StageFixture()
    {
        var dir = ScratchDirectory.Create("acacia-import-safety-");
        var dll = Path.Combine(dir, "TestFixtures.dll");
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, Path.Combine(dir, "TestFixtures.pdb"));
        }
        return dll;
    }

    private static string StageFixtureWithSerializedField(bool addExistingFacade = false)
    {
        var dll = StageFixture();
        RewriteStagedImportFixture(dll, addSerializedField: true, addExistingFacade: addExistingFacade);
        return dll;
    }

    private static string StageFixtureWithExistingFacade()
    {
        var dll = StageFixture();
        RewriteStagedImportFixture(dll, addSerializedField: false, addExistingFacade: true);
        return dll;
    }

    private static string StageFixtureWithConstructorAccessibility(MethodAttributes accessibility)
    {
        string dll = StageFixture();
        using var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true });
        TypeDefinition script = assembly.MainModule.Types.Single(type => type.FullName == PlayerFqn);
        MethodDefinition constructor = script.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0
        );
        constructor.Attributes = constructor.Attributes & ~MethodAttributes.MemberAccessMask | accessibility;
        File.Delete(Path.ChangeExtension(dll, ".pdb"));
        assembly.Write(dll);
        return dll;
    }

    private static string StageFixtureWithNestedScript(TypeAttributes accessibility)
    {
        string dll = StageFixture();
        using var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true });
        ModuleDefinition module = assembly.MainModule;
        var host = new TypeDefinition(
            "Imported",
            "NestedScriptHost",
            TypeAttributes.Class | TypeAttributes.Public,
            module.TypeSystem.Object
        );
        var nested = new TypeDefinition(
            string.Empty,
            "NestedScript",
            TypeAttributes.Class | accessibility,
            module.ImportReference(typeof(Acacia.Engine.AcaciaScript))
        );
        var constructor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        ILProcessor il = constructor.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(
            OpCodes.Call,
            module.ImportReference(
                typeof(Acacia.Engine.AcaciaScript).GetConstructor(
                    System.Reflection.BindingFlags.Instance
                        | System.Reflection.BindingFlags.Public
                        | System.Reflection.BindingFlags.NonPublic,
                    binder: null,
                    Type.EmptyTypes,
                    modifiers: null
                )!
            )
        );
        il.Emit(OpCodes.Ret);
        nested.Methods.Add(constructor);
        host.NestedTypes.Add(nested);
        module.Types.Add(host);
        File.Delete(Path.ChangeExtension(dll, ".pdb"));
        assembly.Write(dll);
        return dll;
    }

    private static void RewriteStagedImportFixture(string dll, bool addSerializedField, bool addExistingFacade)
    {
        using var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true });
        var module = assembly.MainModule;

        if (addSerializedField)
        {
            var script = module.Types.Single(t => t.FullName == PlayerFqn);
            script.Fields.Add(new FieldDefinition("UnsupportedState", FieldAttributes.Public, module.TypeSystem.Int32));
        }

        if (addExistingFacade)
        {
            var facade = new TypeDefinition(
                GeneratedTypeNaming.ModuleFacadeNamespace(module.Assembly.Name.Name),
                GeneratedTypeNaming.ModuleFacadeTypeName,
                TypeAttributes.Public
                    | TypeAttributes.Abstract
                    | TypeAttributes.Sealed
                    | TypeAttributes.Class
                    | TypeAttributes.BeforeFieldInit,
                module.TypeSystem.Object
            );
            var sentinel = new MethodDefinition(
                "RegistrationSentinel",
                MethodAttributes.Public | MethodAttributes.Static,
                module.TypeSystem.Void
            );
            sentinel.Body.GetILProcessor().Emit(OpCodes.Ret);
            facade.Methods.Add(sentinel);
            module.Types.Add(facade);
        }

        File.Delete(Path.ChangeExtension(dll, ".pdb"));
        assembly.Write(dll);
    }

    private static string CreatePureDataAssembly(bool nested, bool isAbstract, string assemblyName = "PureData")
    {
        string directory = ScratchDirectory.Create("acacia-import-pure-data-");
        string path = Path.Combine(directory, $"{assemblyName}.dll");
        var name = new AssemblyNameDefinition(assemblyName, new Version(1, 0, 0, 0));
        using AssemblyDefinition assembly = AssemblyDefinition.CreateAssembly(name, assemblyName, ModuleKind.Dll);
        ModuleDefinition module = assembly.MainModule;
        using AssemblyDefinition engine = AssemblyDefinition.ReadAssembly(ReferencePaths[0]);
        var engineReference = new AssemblyNameReference(engine.Name.Name, engine.Name.Version);
        module.AssemblyReferences.Add(engineReference);
        var dataBase = new TypeReference("Acacia.Engine", "AcaciaDataAsset", module, engineReference);
        TypeAttributes dataAttributes = TypeAttributes.Class | (isAbstract ? TypeAttributes.Abstract : 0);
        if (nested)
        {
            var host = new TypeDefinition(
                "Imported",
                "DataHost",
                TypeAttributes.Class | TypeAttributes.Public,
                module.TypeSystem.Object
            );
            host.NestedTypes.Add(
                new TypeDefinition(string.Empty, "OnlyData", dataAttributes | TypeAttributes.NestedPublic, dataBase)
            );
            module.Types.Add(host);
        }
        else
        {
            module.Types.Add(
                new TypeDefinition("Imported", "OnlyData", dataAttributes | TypeAttributes.Public, dataBase)
            );
        }
        assembly.Write(path);
        return path;
    }

    private static string CreateGeneratedDataOnlyAssembly(bool includeFacade, string assemblyName = "PureData")
    {
        string path = CreatePureDataAssembly(nested: false, isAbstract: false, assemblyName: assemblyName);
        using var assembly = AssemblyDefinition.ReadAssembly(path, new ReaderParameters { InMemory = true });
        ModuleDefinition module = assembly.MainModule;
        const string dataFullName = "Imported.OnlyData";
        ulong dataTypeId = System.IO.Hashing.XxHash64.HashToUInt64(System.Text.Encoding.UTF8.GetBytes(dataFullName));
        AddLiteral(
            module,
            "Acacia.Generated",
            "EcsFieldManifest",
            "Json",
            "{\"schemaVersion\":" + EcsManifestSchema + ",\"referenceTypes\":[],\"types\":[]}"
        );
        AddLiteral(
            module,
            "Acacia.Generated",
            "BehaviorManifest",
            "Json",
            "{\"schemaVersion\":" + ManifestSchema + ",\"behaviors\":[]}"
        );
        AddLiteral(
            module,
            "Acacia.Generated",
            "BehaviorTaskManifest",
            "Json",
            $"{{\"schemaVersion\":{ShippedMetadataCompiler.BehaviorTaskManifestSchemaVersion},"
                + "\"tasks\":[],\"leaves\":[]}"
        );
        AddLiteral(
            module,
            "Acacia.Generated",
            "ZoneSchemaManifest",
            "Json",
            "{\"schemaVersion\":" + ManifestSchema + ",\"schemas\":[]}"
        );
        AddLiteral(
            module,
            "Acacia.Generated",
            "DataAssetManifest",
            "Json",
            $"{{\"schemaVersion\":{ManifestSchema},\"types\":[{{\"fullName\":\"{dataFullName}\",\"name\":\"OnlyData\","
                + $"\"typeId\":{dataTypeId},\"fields\":[]}}]}}"
        );
        AddLiteral(
            module,
            "Acacia.Engine",
            "GeneratedDescriptorManifest",
            "DescriptorManifestJsonLiteral",
            "{\"schemaVersion\":" + ManifestSchema + ",\"components\":[]}"
        );
        if (includeFacade)
        {
            var facade = new TypeDefinition(
                GeneratedTypeNaming.ModuleFacadeNamespace(module.Assembly.Name.Name),
                GeneratedTypeNaming.ModuleFacadeTypeName,
                TypeAttributes.Class | TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
                module.TypeSystem.Object
            );
            foreach (
                string methodName in new[]
                {
                    "RegisterScriptsForNativeHost",
                    "RegisterScriptFactoriesManagedOnly",
                    "RegisterData",
                    "RegisterSerializers",
                }
            )
            {
                var method = new MethodDefinition(
                    methodName,
                    MethodAttributes.Public | MethodAttributes.Static,
                    module.TypeSystem.Void
                );
                method.Body.GetILProcessor().Emit(OpCodes.Ret);
                facade.Methods.Add(method);
            }
            module.Types.Add(facade);
        }
        assembly.Write(path);
        return path;

        static void AddLiteral(
            ModuleDefinition module,
            string typeNamespace,
            string typeName,
            string fieldName,
            string value
        )
        {
            var type = new TypeDefinition(
                typeNamespace,
                typeName,
                TypeAttributes.Class | TypeAttributes.Abstract | TypeAttributes.Sealed,
                module.TypeSystem.Object
            );
            type.Fields.Add(
                new FieldDefinition(
                    fieldName,
                    FieldAttributes.Assembly
                        | FieldAttributes.Static
                        | FieldAttributes.Literal
                        | FieldAttributes.HasDefault,
                    module.TypeSystem.String
                )
                {
                    Constant = value,
                }
            );
            module.Types.Add(type);
        }
    }

    private static void AssertFieldlessLayoutOverride(TypeDefinition type)
    {
        MethodDefinition getter = type.Methods.Single(method =>
            method.Name == "get_WovenScriptLayoutId" && method.Parameters.Count == 0
        );
        Instruction[] instructions = getter
            .Body.Instructions.Where(instruction => instruction.OpCode != OpCodes.Nop)
            .ToArray();
        Assert.Equal(2, instructions.Length);
        Assert.Equal(OpCodes.Ldc_I8, instructions[0].OpCode);
        Assert.Equal(OpCodes.Ret, instructions[1].OpCode);
        ulong layoutId = unchecked((ulong)Assert.IsType<long>(instructions[0].Operand));
        Assert.NotEqual(0UL, layoutId);
        Assert.Single(getter.Overrides);
        Assert.Equal("Acacia.Engine.AcaciaScript", getter.Overrides[0].DeclaringType.FullName);
        CustomAttribute attribute = type.CustomAttributes.Single(candidate =>
            candidate.AttributeType.FullName == "Acacia.Engine.CompilerServices.AcaciaWovenFieldsAttribute"
        );
        Assert.Equal(layoutId, Assert.IsType<ulong>(attribute.ConstructorArguments[1].Value));
    }

    private static TypeDefinition AddConstructibleType(
        ModuleDefinition module,
        string typeNamespace,
        string typeName,
        TypeReference baseType,
        MethodReference baseConstructor
    )
    {
        var type = new TypeDefinition(typeNamespace, typeName, TypeAttributes.Class | TypeAttributes.Public, baseType);
        var constructor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        ILProcessor il = constructor.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, module.ImportReference(baseConstructor));
        il.Emit(OpCodes.Ret);
        type.Methods.Add(constructor);
        return type;
    }

    private static MethodDefinition AddVoidMethod(
        ModuleDefinition module,
        TypeDefinition type,
        string name,
        MethodAttributes attributes
    )
    {
        var method = new MethodDefinition(name, attributes, module.TypeSystem.Void);
        if (!method.IsAbstract)
            method.Body.GetILProcessor().Emit(OpCodes.Ret);
        type.Methods.Add(method);
        return method;
    }

    private static MethodDefinition AddAttributeType(
        ModuleDefinition module,
        string typeNamespace,
        string typeName,
        params TypeReference[] parameterTypes
    )
    {
        var type = new TypeDefinition(
            typeNamespace,
            typeName,
            TypeAttributes.Class | TypeAttributes.Public | TypeAttributes.Sealed,
            module.ImportReference(typeof(Attribute))
        );
        var constructor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        foreach (TypeReference parameterType in parameterTypes)
        {
            constructor.Parameters.Add(
                new ParameterDefinition(parameterType.Name, ParameterAttributes.None, parameterType)
            );
        }
        constructor.Body.GetILProcessor().Emit(OpCodes.Ret);
        type.Methods.Add(constructor);
        module.Types.Add(type);
        return constructor;
    }

    private static int CountCalls(MethodDefinition method, string name) =>
        method.Body.Instructions.Count(instruction =>
            instruction.OpCode.Code is Code.Call or Code.Callvirt
            && instruction.Operand is MethodReference reference
            && reference.Name == name
        );

    private static void WriteWithoutSymbols(AssemblyDefinition assembly, string path)
    {
        File.Delete(Path.ChangeExtension(path, ".pdb"));
        assembly.Write(path);
    }

    private static void RewriteMarkerVersion(string dll, int version)
    {
        using var assembly = AssemblyDefinition.ReadAssembly(dll, new ReaderParameters { InMemory = true });
        var marker = assembly.CustomAttributes.Single(a => a.AttributeType.FullName == MarkerPass.MarkerFullName);
        marker.ConstructorArguments[0] = new CustomAttributeArgument(marker.ConstructorArguments[0].Type, version);

        File.Delete(Path.ChangeExtension(dll, ".pdb"));
        assembly.Write(dll);
    }

    private static IReadOnlyList<string> NonEmptyLines(string path) =>
        File.ReadAllLines(path).Where(line => line.Length > 0).ToArray();
}
