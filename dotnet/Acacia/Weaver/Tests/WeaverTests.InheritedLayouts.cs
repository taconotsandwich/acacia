using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    // Two assemblies, as the generator leaves them: an abstract base with two fixed fields, and
    // a script deriving from it elsewhere. The woven base must be the fields' only storage.
    private const string SharedBaseName = "SharedBase";
    private const string DerivedScriptName = "DerivedScript";
    private const string FixtureNamespace = "Acacia.Weaver.TestFixtures";

    [Fact]
    public void A_base_field_is_woven_once_and_a_script_in_another_assembly_uses_its_slot()
    {
        string dir = NewInheritedFixtureDirectory();
        string baseDll = BuildSharedBaseAssembly(dir, describeBase: true);
        Weaver.Run(new WeaveOptions(baseDll, ReferencePaths));

        using (AssemblyDefinition wovenBase = AssemblyDefinition.ReadAssembly(baseDll))
        {
            TypeDefinition shared = wovenBase.MainModule.GetType(FixtureNamespace, SharedBaseName);
            Assert.DoesNotContain(shared.Fields, field => field.Name == "Speed");
            Assert.Single(shared.Properties, property => property.Name == "Speed");
            Assert.Equal("1:Speed:0:4:0;2:Range:4:4:0", WovenTable(shared));
        }

        string derivedDll = BuildDerivedScriptAssembly(dir, baseDll, "Speed", "Range", "Own");
        Weaver.Run(new WeaveOptions(derivedDll, ReferencesWith(baseDll)));

        using AssemblyDefinition wovenDerived = AssemblyDefinition.ReadAssembly(derivedDll);
        TypeDefinition derived = wovenDerived.MainModule.GetType(FixtureNamespace, DerivedScriptName);
        Assert.Single(derived.Properties);
        Assert.Equal("Own", derived.Properties[0].Name);
        Assert.Equal("1:Speed:0:4:0;2:Range:4:4:0;3:Own:8:4:0", WovenTable(derived));
    }

    [Fact]
    public void A_private_base_field_is_woven_to_a_private_property_and_a_script_in_another_assembly_uses_its_slot()
    {
        string dir = NewInheritedFixtureDirectory();
        string baseDll = BuildSharedBaseAssembly(dir, describeBase: true, FieldAttributes.Private);
        Weaver.Run(new WeaveOptions(baseDll, ReferencePaths));

        using (AssemblyDefinition wovenBase = AssemblyDefinition.ReadAssembly(baseDll))
        {
            TypeDefinition shared = wovenBase.MainModule.GetType(FixtureNamespace, SharedBaseName);
            Assert.DoesNotContain(shared.Fields, field => field.Name == "Speed");
            Assert.All(shared.Properties, property =>
            {
                Assert.True(property.GetMethod.IsPrivate);
                Assert.True(property.SetMethod.IsPrivate);
            });
            Assert.Equal("1:Speed:0:4:0;2:Range:4:4:0", WovenTable(shared));
        }

        string derivedDll = BuildDerivedScriptAssembly(dir, baseDll, "Speed", "Range", "Own");
        Weaver.Run(new WeaveOptions(derivedDll, ReferencesWith(baseDll)));

        using AssemblyDefinition wovenDerived = AssemblyDefinition.ReadAssembly(derivedDll);
        TypeDefinition derived = wovenDerived.MainModule.GetType(FixtureNamespace, DerivedScriptName);
        Assert.Equal("Own", Assert.Single(derived.Properties).Name);
        Assert.Equal("1:Speed:0:4:0;2:Range:4:4:0;3:Own:8:4:0", WovenTable(derived));
    }

    [Fact]
    public void A_script_that_leaves_out_a_private_base_field_is_refused()
    {
        string dir = NewInheritedFixtureDirectory();
        string baseDll = BuildSharedBaseAssembly(dir, describeBase: true, FieldAttributes.Private);
        Weaver.Run(new WeaveOptions(baseDll, ReferencePaths));

        string derivedDll = BuildDerivedScriptAssembly(dir, baseDll, "Own");
        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(derivedDll, ReferencesWith(baseDll)))
        );

        Assert.Contains("'Speed'", error.Message);
        Assert.Contains("must start with its base's", error.Message);
    }

    [Fact]
    public void A_script_whose_layout_does_not_start_with_its_base_is_refused()
    {
        string dir = NewInheritedFixtureDirectory();
        string baseDll = BuildSharedBaseAssembly(dir, describeBase: true);
        Weaver.Run(new WeaveOptions(baseDll, ReferencePaths));

        string derivedDll = BuildDerivedScriptAssembly(dir, baseDll, "Own", "Speed", "Range");
        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(derivedDll, ReferencesWith(baseDll)))
        );

        Assert.Contains("'Speed'", error.Message);
        Assert.Contains("must start with its base's", error.Message);
    }

    [Fact]
    public void A_field_inherited_from_an_assembly_that_did_not_weave_it_is_refused()
    {
        string dir = NewInheritedFixtureDirectory();
        string baseDll = BuildSharedBaseAssembly(dir, describeBase: false);
        Weaver.Run(new WeaveOptions(baseDll, ReferencePaths));

        string derivedDll = BuildDerivedScriptAssembly(dir, baseDll, "Speed", "Range", "Own");
        WeaverException error = Assert.Throws<WeaverException>(() =>
            Weaver.Run(new WeaveOptions(derivedDll, ReferencesWith(baseDll)))
        );

        Assert.Contains("'Speed'", error.Message);
        Assert.Contains("did not weave it", error.Message);
    }

    private static IReadOnlyList<string> ReferencesWith(string assembly)
    {
        return ReferencePaths.Append(assembly).ToArray();
    }

    private static string WovenTable(TypeDefinition type)
    {
        CustomAttribute attribute = Assert.Single(type.CustomAttributes, candidate =>
            candidate.AttributeType.Name == "AcaciaWovenFieldsAttribute"
        );
        return (string)attribute.ConstructorArguments[2].Value;
    }

    private static string NewInheritedFixtureDirectory()
    {
        string dir = ScratchDirectory.Create("acacia-weaver-inherited-");
        // The engine sits next to the game assemblies, as in a real game output.
        File.Copy(Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"), Path.Combine(dir, "Acacia.Engine.dll"));
        return dir;
    }

    private static string BuildSharedBaseAssembly(
        string dir,
        bool describeBase,
        FieldAttributes fieldAccess = FieldAttributes.Public
    )
    {
        string dll = Path.Combine(dir, "SharedBaseGame.dll");
        using AssemblyDefinition assembly = NewFixtureAssembly("SharedBaseGame", dir);
        ModuleDefinition module = assembly.MainModule;
        using AssemblyDefinition engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll")
        );
        AddFloatScript(
            module,
            SharedBaseName,
            TypeAttributes.Abstract,
            engine.MainModule.GetType("Acacia.Engine.AcaciaScript"),
            fieldAccess,
            "Speed",
            "Range"
        );

        TypeDefinition manifest = AddManifest(module, "{\"schemaVersion\":" + EcsManifestSchema + ",\"types\":[]}");
        if (describeBase)
        {
            AddManifestConst(
                module,
                manifest,
                "InheritableBasesJson",
                WithStrictSchema(FloatFieldsManifest(SharedBaseName, 2, "Speed", "Range"))
            );
        }

        WriteFixtureAssembly(assembly, dll);
        return dll;
    }

    private static string BuildDerivedScriptAssembly(string dir, string baseDll, params string[] manifestFields)
    {
        string dll = Path.Combine(dir, "DerivedGame.dll");
        using AssemblyDefinition assembly = NewFixtureAssembly("DerivedGame", dir);
        ModuleDefinition module = assembly.MainModule;
        using AssemblyDefinition shared = AssemblyDefinition.ReadAssembly(baseDll);
        // Generated registration makes every real script assembly reference the engine.
        using AssemblyDefinition engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll")
        );
        module.ImportReference(engine.MainModule.GetType("Acacia.Engine.AcaciaScript"));
        AddFloatScript(
            module,
            DerivedScriptName,
            TypeAttributes.Sealed,
            shared.MainModule.GetType(FixtureNamespace, SharedBaseName),
            FieldAttributes.Public,
            "Own"
        );
        AddManifest(module, FloatFieldsManifest(DerivedScriptName, 1, manifestFields));
        WriteFixtureAssembly(assembly, dll);
        return dll;
    }

    private static AssemblyDefinition NewFixtureAssembly(string name, string dir)
    {
        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);
        resolver.AddSearchDirectory(dir);
        return AssemblyDefinition.CreateAssembly(
            new AssemblyNameDefinition(name, new Version(1, 0, 0, 0)),
            name,
            new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver }
        );
    }

    private static void AddFloatScript(
        ModuleDefinition module,
        string name,
        TypeAttributes attributes,
        TypeDefinition baseType,
        FieldAttributes fieldAccess,
        params string[] fields
    )
    {
        var script = new TypeDefinition(
            FixtureNamespace,
            name,
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit | attributes,
            module.ImportReference(baseType)
        );
        module.Types.Add(script);
        foreach (string field in fields)
        {
            script.Fields.Add(new FieldDefinition(field, fieldAccess, module.TypeSystem.Single));
        }

        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        ILProcessor il = ctor.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(
            OpCodes.Call,
            module.ImportReference(
                baseType.Methods.Single(method =>
                    method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0
                )
            )
        );
        il.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);
    }

    private static TypeDefinition AddManifest(ModuleDefinition module, string json)
    {
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object
        );
        module.Types.Add(manifest);
        AddManifestConst(module, manifest, "Json", json);
        return manifest;
    }

    private static void AddManifestConst(ModuleDefinition module, TypeDefinition manifest, string name, string json)
    {
        manifest.Fields.Add(
            new FieldDefinition(
                name,
                FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
                module.TypeSystem.String
            )
            {
                Constant = json,
            }
        );
    }

    private static string FloatFieldsManifest(string script, int typeId, params string[] fields)
    {
        IEnumerable<string> entries = fields.Select(field =>
            $"{{\"name\":\"{field}\",\"rustType\":\"test\",\"memberPath\":[\"{field}\"],\"size\":4,\"align\":4,"
            + "\"typeTag\":0,\"hasInitializer\":false,\"defaultValue\":0}"
        );
        return $"{{\"schemaVersion\":{EcsManifestSchema},"
            + $"\"types\":[{{\"fullName\":\"{FixtureNamespace}.{script}\",\"typeId\":{typeId},"
            + $"\"fixedFields\":[{string.Join(",", entries)}],\"dynamicFields\":[],\"aggregateFields\":[]}}]}}";
    }
}
