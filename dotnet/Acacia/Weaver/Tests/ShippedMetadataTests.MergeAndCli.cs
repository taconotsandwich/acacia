using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCompiler;

namespace Acacia.Weaver.Tests;

public sealed partial class ShippedMetadataTests
{
    [Fact]
    public void Merge_rejects_malformed_descriptor_classification_refs_and_field_types()
    {
        AssertDescriptorRejected(
            "DescriptorMissingDimension.Script",
            component => component.Remove("dimension"),
            "missing or unknown properties"
        );
        foreach (string dimension in new[] { "general", "requires2D", "requires3D" })
        {
            AssertDescriptorRejected(
                "DescriptorDimension.Script",
                component => component["dimension"] = dimension,
                "dimension inconsistent"
            );
        }
        AssertDescriptorRejected(
            "DescriptorClassification.Script",
            component => component["classification"]!["authoring"] = "yes",
            "invalid classification"
        );
        AssertDescriptorRejected(
            "DescriptorHiddenAuthoring.Script",
            component => component["classification"]!["hidden"] = true,
            "invalid classification"
        );
        AssertDescriptorRejected(
            "DescriptorCategory.Script",
            component => component["category"] = "rendering",
            "invalid menu placement"
        );
        AssertDescriptorRejected(
            "DescriptorEmptyGroup.Script",
            component => component["category"] = new JsonObject { ["custom"] = " " },
            "invalid menu placement"
        );
        AssertDescriptorRejected(
            "DescriptorMenuOrder.Script",
            component => component["menuOrder"] = "first",
            "invalid menu placement"
        );
        AssertDescriptorRejected(
            "DescriptorMenuPath.Script",
            component => component["menuPath"] = "Gameplay/Health",
            "missing or unknown properties"
        );
        AssertDescriptorRejected(
            "DescriptorRequired.Script",
            component =>
                component["required"]!
                    .AsArray()
                    .Add(new JsonObject { ["id"] = "not-canonical", ["key"] = "acacia.core.Transform3D" }),
            "noncanonical required ref"
        );
        AssertDescriptorRejected(
            "DescriptorFieldType.Script",
            component => component["fields"]![0]!["ty"]!["kind"] = "mystery",
            "unknown field type"
        );
        AssertDescriptorRejected(
            "DescriptorEnumNoValues.Script",
            component =>
                component["fields"]![0]!["ty"] = new JsonObject
                {
                    ["kind"] = "enum",
                    ["variants"] = new JsonArray("First"),
                },
            "descriptor enum field type"
        );
        AssertDescriptorRejected(
            "DescriptorEnumValueCount.Script",
            component =>
                component["fields"]![0]!["ty"] = new JsonObject
                {
                    ["kind"] = "enum",
                    ["variants"] = new JsonArray("First"),
                    ["values"] = new JsonArray(1, 2),
                },
            "malformed enum variants"
        );
        AssertDescriptorRejected(
            "DescriptorEnumValue.Script",
            component =>
                component["fields"]![0]!["ty"] = new JsonObject
                {
                    ["kind"] = "enum",
                    ["variants"] = new JsonArray("First"),
                    ["values"] = new JsonArray(true),
                },
            "malformed enum variants"
        );

        static void AssertDescriptorRejected(string fullName, Action<JsonObject> mutate, string expected)
        {
            JsonObject descriptor = ValidDescriptorManifest(fullName);
            JsonObject component = descriptor["components"]![0]!.AsObject();
            mutate(component);
            ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(
                CreateAssembly(
                    fullName.Replace('.', '_'),
                    ScriptManifest(fullName, 1),
                    descriptorManifest: descriptor.ToJsonString()
                )
            );
            WeaverException error = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Merge([assembly]));
            Assert.Contains(expected, error.Message, StringComparison.Ordinal);
        }
    }

    /// <summary>
    /// [AddComponentMenu] and [HideInAddComponentMenu] reach the descriptor
    /// as a custom category, a display name of its own, a menu order and the
    /// hidden classification, and the merge takes all of them.
    /// </summary>
    [Fact]
    public void Merge_accepts_a_script_menu_placement()
    {
        const string fullName = "DescriptorPlacement.Script";
        JsonObject descriptor = ValidDescriptorManifest(fullName);
        JsonObject component = descriptor["components"]![0]!.AsObject();
        component["displayName"] = "Health";
        component["category"] = new JsonObject { ["custom"] = "Gameplay/Combat" };
        component["menuOrder"] = -10;
        component["classification"]!["authoring"] = false;
        component["classification"]!["hidden"] = true;
        ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                fullName.Replace('.', '_'),
                ScriptManifest(fullName, 1),
                descriptorManifest: descriptor.ToJsonString()
            )
        );

        ShippedMetadataCompiler.Merge([assembly]);
    }

    [Fact]
    public void Merge_accepts_a_script_enum_stating_its_members_values()
    {
        const string fullName = "DescriptorEnumValues.Script";
        JsonObject descriptor = ValidDescriptorManifest(fullName);
        descriptor["components"]![0]!["fields"]![0]!["ty"] = new JsonObject
        {
            ["kind"] = "enum",
            ["variants"] = new JsonArray("Back", "Top"),
            ["values"] = new JsonArray(-7, "18446744073709551615"),
        };
        ShippedMetadataCompiler.Merge([
            ShippedMetadataCompiler.Extract(
                CreateAssembly(
                    fullName.Replace('.', '_'),
                    ScriptManifest(fullName, 1),
                    descriptorManifest: descriptor.ToJsonString()
                )
            ),
        ]);
    }

    [Fact]
    public void Merge_accepts_a_script_help_url_and_icon_and_rejects_a_blank_one()
    {
        const string fullName = "DescriptorLinks.Script";
        JsonObject descriptor = ValidDescriptorManifest(fullName);
        JsonObject component = descriptor["components"]![0]!.AsObject();
        component["helpUrl"] = "https://docs.example.com/script";
        component["icon"] = "assets/icons/script.png";
        ShippedMetadataCompiler.Merge([
            ShippedMetadataCompiler.Extract(
                CreateAssembly(
                    fullName.Replace('.', '_'),
                    ScriptManifest(fullName, 1),
                    descriptorManifest: descriptor.ToJsonString()
                )
            ),
        ]);

        component["icon"] = " ";
        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([
                ShippedMetadataCompiler.Extract(
                    CreateAssembly(
                        fullName.Replace('.', '_') + "_Blank",
                        ScriptManifest(fullName, 1),
                        descriptorManifest: descriptor.ToJsonString()
                    )
                ),
            ])
        );
        Assert.Contains("has an invalid icon", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Merge_accepts_a_script_selection_base_and_rejects_a_non_boolean_one()
    {
        const string fullName = "DescriptorSelection.Script";
        JsonObject descriptor = ValidDescriptorManifest(fullName);
        JsonObject component = descriptor["components"]![0]!.AsObject();
        component["selectionBase"] = true;
        ShippedMetadataCompiler.Merge([
            ShippedMetadataCompiler.Extract(
                CreateAssembly(
                    fullName.Replace('.', '_'),
                    ScriptManifest(fullName, 1),
                    descriptorManifest: descriptor.ToJsonString()
                )
            ),
        ]);

        component["selectionBase"] = "yes";
        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([
                ShippedMetadataCompiler.Extract(
                    CreateAssembly(
                        fullName.Replace('.', '_') + "_Text",
                        ScriptManifest(fullName, 1),
                        descriptorManifest: descriptor.ToJsonString()
                    )
                ),
            ])
        );
        Assert.Contains("has an invalid selectionBase", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Merge_rejects_cross_assembly_data_conflicts_and_malformed_descriptors()
    {
        string data =
            $"{{\"schemaVersion\":{ManifestSchema},\"types\":[{{\"fullName\":\"Shared.Data\",\"name\":\"Data\",\""
            + $"typeId\":{CanonicalTypeId("Shared.Data")},\"fields\":[]}}]}}";
        string descriptor =
            "{\"schemaVersion\":"
            + ManifestSchema
            + ",\"components\":[{\"id\":\"shared-id\",\"key\":\"shared-key\",\"name\":\"Script\",\"fields\":[]}]}";
        ShippedAssemblyMetadata first = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "ArtifactConflict.First",
                ScriptManifest("ArtifactConflict.FirstScript", 69),
                dataManifest: data
            )
        );
        ShippedAssemblyMetadata second = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "ArtifactConflict.Second",
                ScriptManifest("ArtifactConflict.SecondScript", 70),
                dataManifest: data
            )
        );

        WeaverException dataError = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([first, second])
        );
        Assert.Contains("data type manifest fullName", dataError.Message, StringComparison.Ordinal);

        second = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "ArtifactConflict.Descriptor",
                ScriptManifest("ArtifactConflict.DescriptorScript", 71),
                descriptorManifest: descriptor
            )
        );
        first = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "ArtifactConflict.DescriptorFirst",
                ScriptManifest("ArtifactConflict.DescriptorFirstScript", 72),
                descriptorManifest: descriptor
            )
        );
        WeaverException descriptorError = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([first, second])
        );
        Assert.Contains("missing or unknown properties", descriptorError.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Merge_retains_every_imported_assembly_literal_manifest()
    {
        ShippedAssemblyMetadata host = ShippedMetadataCompiler.Extract(
            CreateAssembly("Retained.Host", ScriptManifest("Retained.HostScript", 73))
        );
        ShippedAssemblyMetadata imported = ShippedMetadataCompiler.Extract(
            CreateAssembly("Retained.Imported", ScriptManifest("Retained.ImportedScript", 74))
        );

        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([imported, host]);

        Assert.Contains("Retained.HostScript", artifacts.BehaviorManifest, StringComparison.Ordinal);
        Assert.Contains("Retained.ImportedScript", artifacts.BehaviorManifest, StringComparison.Ordinal);
        Assert.Contains("Retained.Host.Data", artifacts.DataManifest, StringComparison.Ordinal);
        Assert.Contains("Retained.Imported.Data", artifacts.DataManifest, StringComparison.Ordinal);
        Assert.Contains(
            "script://GameAssembly/Retained.HostScript",
            artifacts.DescriptorManifest,
            StringComparison.Ordinal
        );
        Assert.Contains(
            "script://GameAssembly/Retained.ImportedScript",
            artifacts.DescriptorManifest,
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void Write_commits_all_five_artifacts()
    {
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Compile([
            CreateAssembly("FiveFiles", ScriptManifest("FiveFiles.Script", 66)),
        ]);
        string root = ScratchDirectory.Create("acacia-shipped-metadata-five-files-");
        string rust = Path.Combine(root, "rust");
        string binary = Path.Combine(root, "binary");

        ShippedMetadataCompiler.Write(artifacts, rust, binary);

        Assert.Equal(artifacts.ScriptFields, File.ReadAllText(Path.Combine(rust, "script_fields.rs")));
        Assert.Equal(artifacts.FieldMap, File.ReadAllBytes(Path.Combine(binary, "field_map.bin")));
        Assert.Equal(artifacts.BehaviorManifest, File.ReadAllText(Path.Combine(binary, "behavior_manifest.json")));
        Assert.Equal(artifacts.DataManifest, File.ReadAllText(Path.Combine(binary, "data_manifest.json")));
        Assert.Equal(artifacts.DescriptorManifest, File.ReadAllText(Path.Combine(binary, "descriptor_manifest.json")));
        Assert.Equal(
            artifacts.BehaviorTaskManifest,
            File.ReadAllText(Path.Combine(binary, "behavior_task_manifest.json"))
        );
        Assert.Equal(artifacts.ZoneSchemaManifest, File.ReadAllText(Path.Combine(binary, "zone_schema_manifest.json")));
    }

    [Fact]
    public void Write_preflight_failure_leaves_existing_artifacts_unchanged()
    {
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Compile([
            CreateAssembly("AtomicFailure", ScriptManifest("AtomicFailure.Script", 67)),
        ]);
        string root = ScratchDirectory.Create("acacia-shipped-metadata-atomic-failure-");
        string rust = Path.Combine(root, "rust");
        string binary = Path.Combine(root, "binary");
        Directory.CreateDirectory(rust);
        Directory.CreateDirectory(binary);
        string rustPath = Path.Combine(rust, "script_fields.rs");
        string fieldMapPath = Path.Combine(binary, "field_map.bin");
        File.WriteAllText(rustPath, "old-rust");
        File.WriteAllText(fieldMapPath, "old-map");
        Directory.CreateDirectory(Path.Combine(binary, "descriptor_manifest.json"));

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Write(artifacts, rust, binary)
        );

        Assert.Contains("is a directory", error.Message, StringComparison.Ordinal);
        Assert.Equal("old-rust", File.ReadAllText(rustPath));
        Assert.Equal("old-map", File.ReadAllText(fieldMapPath));
        Assert.False(File.Exists(Path.Combine(binary, "behavior_manifest.json")));
        Assert.False(File.Exists(Path.Combine(binary, "data_manifest.json")));
    }

    [Fact]
    public void Metadata_CLI_requires_current_woven_inputs_and_emits_all_artifacts()
    {
        string assembly = CreateAssembly("CliMetadata", ScriptManifest("CliMetadata.Script", 68));
        string root = ScratchDirectory.Create("acacia-shipped-metadata-cli-");
        string rust = Path.Combine(root, "rust");
        string binary = Path.Combine(root, "binary");

        int exitCode = WeaverCli.Run([
            "--metadata",
            "--assembly",
            assembly,
            "--rust-output-dir",
            rust,
            "--binary-output-dir",
            binary,
        ]);

        Assert.Equal(0, exitCode);
        Assert.True(File.Exists(Path.Combine(rust, "script_fields.rs")));
        Assert.True(File.Exists(Path.Combine(binary, "field_map.bin")));
        Assert.True(File.Exists(Path.Combine(binary, "behavior_manifest.json")));
        Assert.True(File.Exists(Path.Combine(binary, "data_manifest.json")));
        Assert.True(File.Exists(Path.Combine(binary, "descriptor_manifest.json")));
        Assert.True(File.Exists(Path.Combine(binary, "behavior_task_manifest.json")));
    }

    [Fact]
    public void Metadata_CLI_rejects_unwoven_input_before_writing_any_artifact()
    {
        string assembly = CreateAssembly("CliUnwoven", ScriptManifest("CliUnwoven.Script", 75), markerVersion: null);
        string root = ScratchDirectory.Create("acacia-shipped-metadata-cli-unwoven-");
        string rust = Path.Combine(root, "rust");
        string binary = Path.Combine(root, "binary");

        int exitCode = WeaverCli.Run([
            "--metadata",
            "--assembly",
            assembly,
            "--rust-output-dir",
            rust,
            "--binary-output-dir",
            binary,
        ]);

        Assert.Equal(1, exitCode);
        Assert.False(Directory.Exists(rust));
        Assert.False(Directory.Exists(binary));
    }

    [Fact]
    public void Extract_reads_woven_assembly_with_enum_attribute_from_uncopied_editor_assembly()
    {
        (string gameAssembly, string editorAssembly) = CreateAssemblyWithUncopiedEditorAttribute();
        string root = ScratchDirectory.Create("acacia-shipped-metadata-editor-attr-");
        string rust = Path.Combine(root, "rust");
        string binary = Path.Combine(root, "binary");

        ShippedAssemblyMetadata extracted = ShippedMetadataCompiler.Extract(gameAssembly);
        Assert.Single(extracted.TypeFingerprints);
        Assert.Equal("EditorAttrFixture.GameplayScript", extracted.TypeFingerprints[0].FullName);

        int exitCode = WeaverCli.Run([
            "--metadata",
            "--assembly",
            gameAssembly,
            "--reference",
            editorAssembly,
            "--rust-output-dir",
            rust,
            "--binary-output-dir",
            binary,
        ]);

        Assert.Equal(0, exitCode);
        Assert.True(File.Exists(Path.Combine(rust, "script_fields.rs")));
        Assert.True(File.Exists(Path.Combine(binary, "field_map.bin")));
        Assert.False(File.Exists(Path.Combine(Path.GetDirectoryName(gameAssembly)!, Path.GetFileName(editorAssembly))));
    }

    private static (string GameAssemblyPath, string EditorAssemblyPath) CreateAssemblyWithUncopiedEditorAttribute()
    {
        string editorDir = ScratchDirectory.Create("acacia-shipped-metadata-editor-ref-");
        string editorPath = Path.Combine(editorDir, "Acacia.Editor.dll");
        var editorName = new AssemblyNameDefinition("Acacia.Editor", new Version(1, 0, 0, 0));
        using (
            AssemblyDefinition editor = AssemblyDefinition.CreateAssembly(editorName, "Acacia.Editor", ModuleKind.Dll)
        )
        {
            ModuleDefinition editorModule = editor.MainModule;
            var dockArea = new TypeDefinition(
                "Acacia.Editor.Windows",
                "DockArea",
                TypeAttributes.Public | TypeAttributes.Sealed,
                editorModule.ImportReference(typeof(Enum))
            );
            dockArea.Fields.Add(
                new FieldDefinition(
                    "value__",
                    FieldAttributes.Public | FieldAttributes.SpecialName | FieldAttributes.RTSpecialName,
                    editorModule.TypeSystem.Int32
                )
            );
            dockArea.Fields.Add(
                new FieldDefinition(
                    "Center",
                    FieldAttributes.Public
                        | FieldAttributes.Static
                        | FieldAttributes.Literal
                        | FieldAttributes.HasDefault,
                    dockArea
                )
                {
                    Constant = 4,
                }
            );
            editorModule.Types.Add(dockArea);

            var editorWindow = new TypeDefinition(
                "Acacia.Editor.Windows",
                "EditorWindow",
                TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Class,
                editorModule.TypeSystem.Object
            );
            editorModule.Types.Add(editorWindow);

            var attrType = new TypeDefinition(
                "Acacia.Editor.Windows",
                "EditorWindowAttribute",
                TypeAttributes.Public | TypeAttributes.Sealed | TypeAttributes.Class,
                editorModule.ImportReference(typeof(Attribute))
            );
            var attrCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public
                    | MethodAttributes.HideBySig
                    | MethodAttributes.SpecialName
                    | MethodAttributes.RTSpecialName,
                editorModule.TypeSystem.Void
            );
            attrCtor.Parameters.Add(
                new ParameterDefinition("id", ParameterAttributes.None, editorModule.TypeSystem.String)
            );
            attrType.Methods.Add(attrCtor);
            var dockField = new FieldDefinition("Dock", FieldAttributes.Public, dockArea);
            attrType.Fields.Add(dockField);
            editorModule.Types.Add(attrType);

            editor.Write(editorPath);
        }

        string gamePath = CreateAssembly("EditorAttrFixture", ScriptManifest("EditorAttrFixture.GameplayScript", 91));
        using (var resolver = new WeaverAssemblyResolver(gamePath, [editorPath]))
        using (
            AssemblyDefinition game = AssemblyDefinition.ReadAssembly(
                gamePath,
                new ReaderParameters
                {
                    ReadingMode = ReadingMode.Immediate,
                    InMemory = true,
                    AssemblyResolver = resolver,
                }
            )
        )
        using (AssemblyDefinition editor = AssemblyDefinition.ReadAssembly(editorPath))
        {
            ModuleDefinition gameModule = game.MainModule;
            TypeDefinition dockAreaDef = editor.MainModule.GetType("Acacia.Editor.Windows.DockArea")!;
            TypeDefinition editorWindowDef = editor.MainModule.GetType("Acacia.Editor.Windows.EditorWindow")!;
            TypeDefinition attrDef = editor.MainModule.GetType("Acacia.Editor.Windows.EditorWindowAttribute")!;
            MethodReference attrCtorRef = gameModule.ImportReference(attrDef.Methods.Single(m => m.IsConstructor));
            TypeReference dockAreaRef = gameModule.ImportReference(dockAreaDef);

            var sampleWindow = new TypeDefinition(
                "EditorAttrFixture",
                "SampleEditorWindow",
                TypeAttributes.Public | TypeAttributes.Sealed | TypeAttributes.Class,
                gameModule.ImportReference(editorWindowDef)
            );
            var attr = new CustomAttribute(attrCtorRef);
            attr.ConstructorArguments.Add(
                new CustomAttributeArgument(gameModule.TypeSystem.String, "fixture.sample-window")
            );
            attr.Fields.Add(new CustomAttributeNamedArgument("Dock", new CustomAttributeArgument(dockAreaRef, 4)));
            sampleWindow.CustomAttributes.Add(attr);
            gameModule.Types.Add(sampleWindow);
            game.Write(gamePath);
        }

        return (gamePath, editorPath);
    }

    private static CanonicalTypeMetadata SyntheticType(
        string fullName,
        ulong typeId,
        byte[] signature,
        ulong fingerprint
    )
    {
        return new CanonicalTypeMetadata(
            fullName,
            typeId,
            [],
            [],
            [],
            new CanonicalStructLayout(0, 1, []),
            fingerprint,
            0,
            signature,
            string.Empty,
            new Dictionary<string, uint>(StringComparer.Ordinal),
            false
        );
    }

    private static ShippedAssemblyMetadata SyntheticAssembly(string assemblyIdentity, CanonicalTypeMetadata type)
    {
        return new ShippedAssemblyMetadata(
            assemblyIdentity,
            Guid.NewGuid(),
            System.Security.Cryptography.SHA256.HashData(Encoding.UTF8.GetBytes(assemblyIdentity)),
            assemblyIdentity + ".dll",
            new CanonicalAssemblyMetadata([type], [], []),
            EmptyBehaviorManifest,
            EmptyDataManifest,
            EmptyDescriptorManifest,
            EmptyBehaviorTaskManifest
        );
    }

    private static CanonicalFixedField SyntheticFixedField(string name)
    {
        using JsonDocument document = JsonDocument.Parse("0");
        return new CanonicalFixedField(
            name,
            "i32",
            [name],
            4,
            4,
            1,
            false,
            false,
            false,
            false,
            document.RootElement.Clone(),
            null,
            []
        );
    }

    private static string CreateAssembly(
        string assemblyName,
        string manifestJson,
        int? markerVersion = Weaver.Version,
        ulong fingerprintDelta = 0,
        string? replaceFieldTable = null,
        ulong typeIdDelta = 0,
        string? behaviorManifest = null,
        string? dataManifest = null,
        string? descriptorManifest = null,
        string? behaviorTaskManifest = null,
        bool poisonManifestInitializers = false
    )
    {
        string directory = ScratchDirectory.Create("acacia-shipped-metadata-");
        string path = Path.Combine(directory, assemblyName + ".dll");
        var name = new AssemblyNameDefinition(assemblyName, new Version(1, 0, 0, 0));
        using AssemblyDefinition assembly = AssemblyDefinition.CreateAssembly(name, assemblyName, ModuleKind.Dll);
        ModuleDefinition module = assembly.MainModule;
        MethodDefinition markerConstructor = AddAttributeType(
            module,
            "AcaciaWeavedAttribute",
            [module.TypeSystem.Int32]
        );
        MethodDefinition fieldsConstructor = AddAttributeType(
            module,
            "AcaciaWovenFieldsAttribute",
            [module.TypeSystem.UInt64, module.TypeSystem.UInt64, module.TypeSystem.String]
        );
        if (markerVersion is int version)
        {
            var marker = new CustomAttribute(markerConstructor);
            marker.ConstructorArguments.Add(new CustomAttributeArgument(module.TypeSystem.Int32, version));
            assembly.CustomAttributes.Add(marker);
        }

        var manifestType = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Class | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object
        );
        manifestType.Fields.Add(
            new FieldDefinition(
                "Json",
                FieldAttributes.Assembly
                    | FieldAttributes.Static
                    | FieldAttributes.Literal
                    | FieldAttributes.HasDefault,
                module.TypeSystem.String
            )
            {
                Constant = manifestJson,
            }
        );
        module.Types.Add(manifestType);
        CanonicalAssemblyMetadata canonical = ShippedMetadataCanonicalizer.Parse(manifestJson, assembly.Name.FullName);
        AddManifestLiterals(
            module,
            assemblyName,
            canonical,
            behaviorManifest,
            dataManifest,
            descriptorManifest,
            behaviorTaskManifest,
            poisonManifestInitializers
        );
        foreach (CanonicalTypeMetadata type in canonical.ScriptTypes.Concat(canonical.ReferenceTypes))
        {
            int separator = type.FullName.LastIndexOf('.');
            string typeNamespace = separator < 0 ? string.Empty : type.FullName[..separator];
            string typeName = separator < 0 ? type.FullName : type.FullName[(separator + 1)..];
            var definition = new TypeDefinition(
                typeNamespace,
                typeName,
                TypeAttributes.Class | TypeAttributes.Public,
                module.TypeSystem.Object
            );
            var fields = new CustomAttribute(fieldsConstructor);
            fields.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.UInt64, unchecked(type.TypeId + typeIdDelta))
            );
            fields.ConstructorArguments.Add(
                new CustomAttributeArgument(
                    module.TypeSystem.UInt64,
                    unchecked(type.LayoutFingerprint + fingerprintDelta)
                )
            );
            fields.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.String, replaceFieldTable ?? type.WovenFieldTable)
            );
            definition.CustomAttributes.Add(fields);
            module.Types.Add(definition);
        }
        assembly.Write(path);
        return path;
    }
}
