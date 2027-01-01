using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Http;
using Acacia.Engine.Persistence;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void EditorPluginContexts_PreserveGameplayBindingsAcrossCandidateLoads()
    {
        byte[] image = CompileEditorContextFixture();
        var contexts = new List<AssemblyLoadContext>();
        var script = new ManualScript();
        var reference = new EditorContextReference();
        Assembly? gameplayAssembly = null;
        AssemblyLoadContext? httpGameplayContext = null;
        PersistenceTypeSchema? optionsSchema = null;
        PersistenceTypeSchema? saveSchema = null;
        ScriptRuntime.ClearManagedScriptFactories();
        ScriptSerializer.ClearGeneratedBindings();
        ScriptReferenceRuntime.ResetForTests();
        try
        {
            ScriptRuntime.RegisterManagedScriptFactory(1, 1, "Existing.Script", 0, () => script);
            RegisterExistingSerializer();
            ScriptReferenceRuntime.RegisterFactory<EditorContextReference>(2, 3, "Existing.Reference", () => reference);

            // A normal load installs generated serializers, data factories and schemas.
            RecordGameplayBindings(LoadCandidate(false));
            AssertGameplayBindings();

            using (ScriptRuntime.EnterEditorPluginContext())
            {
                LoadCandidate(false);
                AssertGameplayBindings();
                using (ScriptRuntime.EnterEditorPluginContext())
                {
                    Assert.True(ScriptRuntime.IsInEditorPluginContext);
                    Assert.Throws<TargetInvocationException>(() => LoadCandidate(true));
                }
                Assert.True(ScriptRuntime.IsInEditorPluginContext);
                AssertGameplayBindings();
            }
            Assert.False(ScriptRuntime.IsInEditorPluginContext);

            Assert.Throws<InvalidOperationException>(
                (Action)(
                    () =>
                    {
                        using var scope = ScriptRuntime.EnterEditorPluginContext();
                        LoadCandidate(false);
                        throw new InvalidOperationException("Rejected declaration candidate");
                    }
                )
            );
            Assert.False(ScriptRuntime.IsInEditorPluginContext);
            AssertGameplayBindings();

            // A later runtime load must still install fresh generated registrations.
            var previousSchema = optionsSchema;
            ScriptSerializer.ClearGeneratedBindings();
            RegisterExistingSerializer();
            RecordGameplayBindings(LoadCandidate(false));
            Assert.NotSame(previousSchema, optionsSchema);
            AssertGameplayBindings();
        }
        finally
        {
            ScriptRuntime.ClearManagedScriptFactories();
            ScriptSerializer.ClearGeneratedBindings();
            ScriptReferenceRuntime.ResetForTests();
            try
            {
                PersistenceRegistry.ResetForPlayExit();
            }
            finally
            {
                if (httpGameplayContext is not null)
                    HttpTypeRegistry.EndGameplayScope(httpGameplayContext);
                foreach (var context in contexts)
                {
                    DataBridge.ReleaseGameplayAssembly(context);
                    context.Unload();
                }
                DataBridge.ClearCache();
            }
        }

        Assembly LoadCandidate(bool reject)
        {
            var context = new AssemblyLoadContext("EditorContextCandidate", isCollectible: true);
            contexts.Add(context);
            if (!ScriptRuntime.IsInEditorPluginContext)
            {
                if (httpGameplayContext is not null)
                    HttpTypeRegistry.EndGameplayScope(httpGameplayContext);
                HttpTypeRegistry.BeginGameplayScope(context);
                httpGameplayContext = context;
            }
            using var stream = new MemoryStream(image, writable: false);
            Assembly assembly = context.LoadFromStream(stream);
            RuntimeHelpers.RunModuleConstructor(assembly.ManifestModule.ModuleHandle);
            Assert.Equal(!ScriptRuntime.IsInEditorPluginContext, HasNetworkRegistration(assembly));
            Assert.Equal(!ScriptRuntime.IsInEditorPluginContext, HasHttpRegistration(assembly));
            assembly.GetType("Candidate")!.GetMethod("Activate")!.Invoke(null, new object[] { reject });
            return assembly;
        }

        void RegisterExistingSerializer()
        {
            ScriptSerializer.RegisterGeneratedModule(
                "Existing",
                new[] { "Existing.Script" },
                _ => new Dictionary<string, object>(),
                (_, _, _) => { },
                value => ReferenceEquals(value, script) ? "Existing.Script" : null
            );
        }

        void RecordGameplayBindings(Assembly assembly)
        {
            gameplayAssembly = assembly;
            optionsSchema = PersistenceRegistry
                .GetOptionsSchemas()
                .Single(schema => schema.Name == "EditorContextOptions");
            saveSchema = PersistenceRegistry.GetSaveSchemas().Single(schema => schema.Name == "EditorContextOptions");
            var field = Assert.Single(optionsSchema.Fields);
            Assert.Equal(new PersistenceFieldSchema("value", "int"), field);
        }

        void AssertGameplayBindings()
        {
            Assert.True(HasNetworkRegistration(gameplayAssembly!));
            Assert.True(HasHttpRegistration(gameplayAssembly!));
            Assert.True(ScriptRuntime.TryCreateScriptByName("Existing.Script", out _, out _, out var created));
            Assert.Same(script, created);
            Assert.True(ScriptSerializer.TryGetGeneratedTypeName(script, out var name));
            Assert.Equal("Existing.Script", name);
            Assert.Equal(1, ScriptReferenceRuntime.RegisteredFactoryCount);
            Assert.Same(reference, ScriptReferenceRuntime.Create(2, "Existing.Reference").Reference);
            var assetId = AssetId.New();
            Assert.Equal(
                0,
                DataBridge.CacheDataAsset(assetId, TestDataPayload.Encode("type = \"EditorContextData\"\nvalue = 37"))
            );
            var data = Assert.IsAssignableFrom<AcaciaDataAsset>(DataBridge.GetCached(assetId));
            Assert.Same(gameplayAssembly, data.GetType().Assembly);
            Assert.Equal(37, data.GetType().GetField("Value")!.GetValue(data));
            Assert.Same(
                optionsSchema,
                PersistenceRegistry.GetOptionsSchemas().Single(schema => schema.Name == "EditorContextOptions")
            );
            Assert.Same(
                saveSchema,
                PersistenceRegistry.GetSaveSchemas().Single(schema => schema.Name == "EditorContextOptions")
            );
        }
    }

    private static bool HasNetworkRegistration(Assembly assembly)
    {
        MethodInfo typeId = typeof(NetTypeRegistry)
            .GetMethod(nameof(NetTypeRegistry.GetTypeId), BindingFlags.NonPublic | BindingFlags.Static)!
            .MakeGenericMethod(assembly.GetType("EditorContextMessage")!);
        try
        {
            typeId.Invoke(null, BindingFlags.DoNotWrapExceptions, null, null, null);
            return true;
        }
        catch (InvalidOperationException)
        {
            return false;
        }
    }

    private static bool HasHttpRegistration(Assembly assembly) =>
        (bool)assembly.GetType("Candidate")!.GetMethod("HasHttpRegistration")!.Invoke(null, null)!;

    private static byte[] CompileEditorContextFixture()
    {
        const string source = """
            using Acacia.Engine;
            using Acacia.Engine.Http;
            using Acacia.Engine.Networking;
            using Acacia.Engine.Persistence;
            using System.Text.Json;
            using System.Text.Json.Serialization;
            using System.Text.Json.Serialization.Metadata;

            [NetMessage]
            public partial struct EditorContextMessage : INetMessage
            {
                public int Value;
            }

            public sealed class EditorContextPayload { }

            [JsonSerializable(typeof(EditorContextPayload))]
            public sealed class EditorContextJsonContext : JsonSerializerContext
            {
                public static EditorContextJsonContext Default { get; } = new();
                private readonly JsonTypeInfo<EditorContextPayload> payload;

                private EditorContextJsonContext() : base(new JsonSerializerOptions())
                {
                    payload = JsonMetadataServices.CreateObjectInfo<EditorContextPayload>(
                        Options, new JsonObjectInfoValues<EditorContextPayload>
                        {
                            ObjectCreator = static () => new EditorContextPayload(),
                        });
                }

                protected override JsonSerializerOptions GeneratedSerializerOptions => null!;
                public override JsonTypeInfo GetTypeInfo(System.Type type) =>
                    type == typeof(EditorContextPayload) ? payload : null!;
            }

            public sealed class EditorContextData : AcaciaDataAsset
            {
                public int Value;
            }

            [System.Serializable, Options]
            public partial class EditorContextOptions
            {
                public int Value = 5;
            }

            public static class Candidate
            {
                public static bool HasHttpRegistration() =>
                    HttpTypeRegistry.TryGet<EditorContextPayload>(out _);

                public static void Activate(bool reject)
                {
                    if (reject)
                        throw new System.InvalidOperationException("Invalid declarations");
                }
            }
            """;
        var compilation = CSharpCompilation.Create(
            "EditorContextRuntimeFixture",
            new[] { CSharpSyntaxTree.ParseText(source) },
            PlatformReferences()
                .Where(reference => reference.Display != typeof(SourceGeneratorTests).Assembly.Location),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true)
        );
        var options = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            }
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[]
            {
                new BehaviourRegistrationGenerator().AsSourceGenerator(),
                new DataAssetGenerator().AsSourceGenerator(),
                new TreeCodecGenerator().AsSourceGenerator(),
                new PersistenceGenerator().AsSourceGenerator(),
                new NetworkingGenerator().AsSourceGenerator(),
                new HttpGenerator().AsSourceGenerator(),
            },
            optionsProvider: options
        );
        driver.RunGeneratorsAndUpdateCompilation(compilation, out var output, out var diagnostics);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        using var image = new MemoryStream();
        var result = output.Emit(image);
        Assert.True(result.Success, string.Join(System.Environment.NewLine, result.Diagnostics));
        return image.ToArray();
    }

    private sealed class EditorContextReference : IAcaciaReferenceObject
    {
        public ReferenceAttachment AcaciaReferenceAttachment => default;
        public ReferenceTypeId AcaciaReferenceTypeId => new(2);
        public ReferenceLayoutId AcaciaReferenceLayoutId => new(3);

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch() { }

        public void BindAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) => throw new NotSupportedException();

        public void InvalidateAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) => throw new NotSupportedException();
    }
}
