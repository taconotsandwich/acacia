using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptRuntimeFieldMapTests
{
    [Theory]
    [InlineData(true, false, false, false)]
    [InlineData(false, true, false, false)]
    [InlineData(false, false, true, false)]
    [InlineData(false, false, false, true)]
    public void BrowserNativeRuntimeAndScriptHarnessHostsAlwaysStartNativeRegistration(
        bool browserBuild,
        bool browserRuntime,
        bool scriptHarnessInstalled,
        bool mainProgramHasNativeRegistrationFfi
    )
    {
        Assert.True(
            ScriptRuntime.HasNativeRegistrationHostForPlatform(
                browserBuild,
                browserRuntime,
                scriptHarnessInstalled,
                mainProgramHasNativeRegistrationFfi
            )
        );
    }

    [Fact]
    public void ManagedOnlyDesktopHostDoesNotStartNativeRegistration()
    {
        Assert.False(ScriptRuntime.HasNativeRegistrationHostForPlatform(false, false, false, false));
    }

    [Fact]
    public void PreparingNativeRegistrationDoesNotClearManagedReferenceFactories()
    {
        const ulong typeId = 0xA6C1_0000_0000_0001;
        const ulong layoutFingerprint = 0xA6C1_0000_0000_0002;
        const string typeName = "Acacia.Engine.Tests.RegistrationReference";
        ScriptReferenceRuntime.RegisterFactory<RegistrationReference>(typeId, layoutFingerprint, typeName, static () =>
            new RegistrationReference()
        );

        ScriptRuntime.PrepareScriptRegistrationState();

        ReferenceFactoryResult result = ScriptReferenceRuntime.Create(typeId, typeName);
        Assert.True(result.Found);
        Assert.IsType<RegistrationReference>(result.Reference);
    }

    [Fact]
    public void ExplicitFieldMapCandidatePrecedesAmbientProbes()
    {
        var path = Path.Combine(
            Path.GetTempPath(),
            "acacia-field-map-test",
            Guid.NewGuid().ToString("N"),
            "field_map.bin"
        );

        ScriptRuntime.ClearFieldMapCandidatePaths();
        ScriptRuntime.AddFieldMapCandidatePath(path);

        var candidates = GetFieldMapCandidatePaths();

        Assert.NotEmpty(candidates);
        Assert.Equal(Path.GetFullPath(path), candidates[0]);
        ScriptRuntime.ClearFieldMapCandidatePaths();
    }

    [Fact]
    public void ExplicitFieldMapCandidateIsSharedThroughProcessEnvironment()
    {
        var path = Path.Combine(
            Path.GetTempPath(),
            "acacia-field-map-test",
            Guid.NewGuid().ToString("N"),
            "field_map.bin"
        );

        ScriptRuntime.ClearFieldMapCandidatePaths();
        ScriptRuntime.AddFieldMapCandidatePath(path);
        var fullPath = Path.GetFullPath(path);

        Assert.Equal(fullPath, System.Environment.GetEnvironmentVariable("ACACIA_MANAGED_FIELD_MAP_PATH"));
        Assert.Equal(fullPath, GetFieldMapCandidatePaths()[0]);

        ScriptRuntime.ClearFieldMapCandidatePaths();
        Assert.Null(System.Environment.GetEnvironmentVariable("ACACIA_MANAGED_FIELD_MAP_PATH"));
    }

    [Fact]
    public void HostFieldMapPathFromNativeInitPrecedesAmbientProbes()
    {
        var path = TemporaryFieldMapPath();

        ScriptRuntime.ClearFieldMapCandidatePaths();
        SetHostFieldMapPath(path);
        try
        {
            Assert.Equal(path, GetFieldMapCandidatePaths()[0]);
        }
        finally
        {
            ScriptRuntime.SetHostFieldMapPath(0, 0);
        }

        Assert.DoesNotContain(path, GetFieldMapCandidatePaths());
    }

    [Fact]
    public void UserFieldMapEnvironmentVariablePrecedesHostFieldMapPath()
    {
        var userPath = TemporaryFieldMapPath();
        var hostPath = TemporaryFieldMapPath();

        ScriptRuntime.ClearFieldMapCandidatePaths();
        System.Environment.SetEnvironmentVariable("ACACIA_MANAGED_FIELD_MAP_PATH", userPath);
        SetHostFieldMapPath(hostPath);
        try
        {
            var candidates = GetFieldMapCandidatePaths();
            Assert.Equal(userPath, candidates[0]);
            Assert.Equal(hostPath, candidates[1]);
        }
        finally
        {
            ScriptRuntime.SetHostFieldMapPath(0, 0);
            ScriptRuntime.ClearFieldMapCandidatePaths();
        }
    }

    [Fact]
    public void EmptyHostFieldMapPathRecordsNone()
    {
        var path = TemporaryFieldMapPath();
        ScriptRuntime.ClearFieldMapCandidatePaths();
        SetHostFieldMapPath(path);

        var pointer = Marshal.StringToCoTaskMemUTF8(path);
        try
        {
            ScriptRuntime.SetHostFieldMapPath(pointer, 0);
            Assert.DoesNotContain(path, GetFieldMapCandidatePaths());
            SetHostFieldMapPath(path);
            ScriptRuntime.SetHostFieldMapPath(0, Encoding.UTF8.GetByteCount(path));
            Assert.DoesNotContain(path, GetFieldMapCandidatePaths());
        }
        finally
        {
            Marshal.FreeCoTaskMem(pointer);
            ScriptRuntime.SetHostFieldMapPath(0, 0);
        }
    }

#if ACACIA_EDITOR
    [Fact]
    public void GameplayAssemblyLoaderPinsAcaciaEngineReferencesToHostAssembly()
    {
        var requested = new AssemblyName("Acacia.Engine, Version=999.0.0.0, Culture=neutral, PublicKeyToken=null");

        Assert.Same(
            typeof(ScriptRuntime).Assembly,
            GameplayAssemblyLoader.ResolveHostAssemblyOverrideForTesting(requested)
        );
    }

    [Fact]
    public void GameplayAssemblyLoaderNeverReusesCollectibleDependencies()
    {
        AssemblyBuilder collectible = AssemblyBuilder.DefineDynamicAssembly(
            new AssemblyName($"AcaciaCollectibleDependency{Guid.NewGuid():N}"),
            AssemblyBuilderAccess.RunAndCollect
        );
        _ = collectible.DefineDynamicModule("Main");

        Assert.True(collectible.IsCollectible);
        Assert.Null(GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(collectible.GetName()));
        Assert.Same(
            typeof(ScriptRuntime).Assembly,
            GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(typeof(ScriptRuntime).Assembly.GetName())
        );
    }

    /// <summary>
    /// A packaged player's entry assembly, reached through hostfxr, gets a load context of its
    /// own with its own engine copy. A game library loaded there is bound to that engine, so
    /// the gameplay context must load its own copy rather than share it.
    /// </summary>
    [Fact]
    public void GameplayAssemblyLoaderNeverReusesAnotherComponentsAssemblies()
    {
        string name = $"AcaciaComponentDependency{Guid.NewGuid():N}";
        using var image = new MemoryStream();
        Assert.True(
            CSharpCompilation
                .Create(
                    name,
                    new[]
                    {
                        CSharpSyntaxTree.ParseText(
                            "public sealed class Marker { }",
                            cancellationToken: TestContext.Current.CancellationToken
                        ),
                    },
                    new[] { MetadataReference.CreateFromFile(typeof(object).Assembly.Location) },
                    new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
                )
                .Emit(image, cancellationToken: TestContext.Current.CancellationToken)
                .Success
        );
        image.Position = 0;
        Assembly component = new AssemblyLoadContext(name, isCollectible: false).LoadFromStream(image);

        Assert.False(component.IsCollectible);
        Assert.Null(GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(component.GetName()));
    }
#endif

    private static string TemporaryFieldMapPath() =>
        Path.Combine(Path.GetTempPath(), "acacia-field-map-test", Guid.NewGuid().ToString("N"), "field_map.bin");

    private static void SetHostFieldMapPath(string path)
    {
        var pointer = Marshal.StringToCoTaskMemUTF8(path);
        try
        {
            ScriptRuntime.SetHostFieldMapPath(pointer, Encoding.UTF8.GetByteCount(path));
        }
        finally
        {
            Marshal.FreeCoTaskMem(pointer);
        }
    }

    private static string[] GetFieldMapCandidatePaths()
    {
        var method = typeof(ScriptRuntime).GetMethod(
            "GetFieldMapCandidatePaths",
            BindingFlags.Static | BindingFlags.NonPublic
        );

        Assert.NotNull(method);
        return Assert.IsType<string[]>(method.Invoke(null, null));
    }

    private sealed class RegistrationReference : IAcaciaReferenceObject
    {
        private const ulong TypeId = 0xA6C1_0000_0000_0001;
        private const ulong LayoutFingerprint = 0xA6C1_0000_0000_0002;
        private ReferenceAttachment _attachment;

        public ReferenceAttachment AcaciaReferenceAttachment => _attachment;
        public ulong AcaciaReferenceTypeId => TypeId;
        public ulong AcaciaReferenceLayoutId => LayoutFingerprint;
        public string AcaciaReferenceConcreteTypeName => "Acacia.Engine.Tests.RegistrationReference";
        public ulong AcaciaReferenceConcreteTypeId => TypeId;
        public ulong AcaciaReferenceExpectedLayoutId => LayoutFingerprint;
        public ulong AcaciaReferenceLayoutHash => LayoutFingerprint;
        public ReadOnlyMemory<byte> AcaciaReferenceFixedBytes => ReadOnlyMemory<byte>.Empty;
        public IReadOnlyList<KeyValuePair<string, ReadOnlyMemory<byte>>> AcaciaReferenceDynamicFields =>
            Array.Empty<KeyValuePair<string, ReadOnlyMemory<byte>>>();
        public IReadOnlyList<ScriptReferenceCapturedDynamicField> AcaciaReferenceDynamicFieldRecords =>
            Array.Empty<ScriptReferenceCapturedDynamicField>();
        public IReadOnlyList<IAcaciaReferenceObject?> AcaciaReferenceChildren => Array.Empty<IAcaciaReferenceObject?>();

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) { }

        public void ClearAcaciaReferenceScratch() { }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId
        )
        {
            _attachment = _attachment.Bind(entityBits, tableOwnerId, referenceId, typeId, layoutId);
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId
        )
        {
            _attachment = _attachment.Invalidate(entityBits, tableOwnerId, referenceId, typeId, layoutId);
        }
    }
}
