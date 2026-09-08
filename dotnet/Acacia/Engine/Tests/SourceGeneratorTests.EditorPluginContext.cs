using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using Acacia.Engine.Serialization;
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
        ScriptRuntime.ClearManagedScriptFactories();
        ScriptSerializer.ClearGeneratedBindings();
        ScriptReferenceRuntime.ResetForTests();
        try
        {
            ScriptRuntime.RegisterManagedScriptFactory(1, 1, "Existing.Script", 0, () => script);
            ScriptSerializer.RegisterGeneratedModule(
                "Existing", new[] { "Existing.Script" },
                (_, writer) => writer.Write(0), (_, _, _) => { },
                value => ReferenceEquals(value, script) ? "Existing.Script" : null);
            ScriptReferenceRuntime.RegisterFactory(2, 3, "Existing.Reference", () => reference);

            // A normal load installs the actual generated module's serializer.
            LoadCandidate(false);
            AssertGameplayBindings();

            using (ScriptRuntime.EnterEditorPluginContext())
            {
                LoadCandidate(false);
                using (ScriptRuntime.EnterEditorPluginContext())
                {
                    Assert.True(ScriptRuntime.IsInEditorPluginContext);
                    Assert.Throws<TargetInvocationException>(() => LoadCandidate(true));
                }
                Assert.True(ScriptRuntime.IsInEditorPluginContext);
                AssertGameplayBindings();
            }
            Assert.False(ScriptRuntime.IsInEditorPluginContext);

            Assert.Throws<InvalidOperationException>((Action)(() =>
            {
                using var scope = ScriptRuntime.EnterEditorPluginContext();
                LoadCandidate(false);
                throw new InvalidOperationException("Rejected declaration candidate");
            }));
            Assert.False(ScriptRuntime.IsInEditorPluginContext);
            AssertGameplayBindings();

            // Once the editor scope ends, automatic registration runs again and
            // correctly rejects another context's conflicting module delegates.
            Assert.Throws<TypeInitializationException>(() => LoadCandidate(false));
            AssertGameplayBindings();
        }
        finally
        {
            ScriptRuntime.ClearManagedScriptFactories();
            ScriptSerializer.ClearGeneratedBindings();
            ScriptReferenceRuntime.ResetForTests();
            foreach (var context in contexts)
                context.Unload();
        }

        void LoadCandidate(bool reject)
        {
            var context = new AssemblyLoadContext("EditorContextCandidate", isCollectible: true);
            contexts.Add(context);
            using var stream = new MemoryStream(image, writable: false);
            Assembly assembly = context.LoadFromStream(stream);
            RuntimeHelpers.RunModuleConstructor(assembly.ManifestModule.ModuleHandle);
            assembly.GetType("Candidate")!.GetMethod("Activate")!.Invoke(null, new object[] { reject });
        }

        void AssertGameplayBindings()
        {
            Assert.True(ScriptRuntime.TryCreateScriptByName("Existing.Script", out _, out _, out var created));
            Assert.Same(script, created);
            Assert.True(ScriptSerializer.TryGetGeneratedTypeName(script, out var name));
            Assert.Equal("Existing.Script", name);
            Assert.Equal(1, ScriptReferenceRuntime.RegisteredFactoryCount);
            Assert.Same(reference, ScriptReferenceRuntime.Create(2, "Existing.Reference").Reference);
        }
    }

    private static byte[] CompileEditorContextFixture()
    {
        const string source = """
            public static class Candidate
            {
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
            PlatformReferences().Where(reference =>
                reference.Display != typeof(SourceGeneratorTests).Assembly.Location),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true));
        var options = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            });
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[]
            {
                new BehaviourRegistrationGenerator().AsSourceGenerator(),
                new DataAssetGenerator().AsSourceGenerator(),
            },
            optionsProvider: options);
        driver.RunGeneratorsAndUpdateCompilation(compilation, out var output, out var diagnostics);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        using var image = new MemoryStream();
        var result = output.Emit(image);
        Assert.True(result.Success, string.Join(Environment.NewLine, result.Diagnostics));
        return image.ToArray();
    }

    private sealed class EditorContextReference : IAcaciaReferenceObject
    {
        public ReferenceAttachment AcaciaReferenceAttachment => default;
        public ulong AcaciaReferenceTypeId => 2;
        public ulong AcaciaReferenceLayoutId => 3;
        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
            => throw new NotSupportedException();
        public void ClearAcaciaReferenceScratch() { }
        public void BindAcaciaReference(ulong entityBits, ulong tableOwnerId, ulong referenceId,
            ulong typeId, ulong layoutId) => throw new NotSupportedException();
        public void InvalidateAcaciaReference(ulong entityBits, ulong tableOwnerId, ulong referenceId,
            ulong typeId, ulong layoutId) => throw new NotSupportedException();
    }
}
