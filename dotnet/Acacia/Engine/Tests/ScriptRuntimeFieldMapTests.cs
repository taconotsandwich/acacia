using System.Reflection;
using System.Reflection.Emit;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptRuntimeFieldMapTests
{
    [Theory]
    [InlineData(true, false, false)]
    [InlineData(false, true, false)]
    [InlineData(false, false, true)]
    public void BrowserAndNativeRuntimeHostsAlwaysStartNativeRegistration(
        bool browserBuild,
        bool browserRuntime,
        bool mainProgramHasNativeRegistrationFfi)
    {
        Assert.True(ScriptRuntime.HasNativeRegistrationHostForPlatform(
            browserBuild,
            browserRuntime,
            mainProgramHasNativeRegistrationFfi));
    }

    [Fact]
    public void ManagedOnlyDesktopHostDoesNotStartNativeRegistration()
    {
        Assert.False(ScriptRuntime.HasNativeRegistrationHostForPlatform(false, false, false));
    }

    [Fact]
    public void PreparingNativeRegistrationDoesNotClearManagedReferenceFactories()
    {
        const ulong typeId = 0xA6C1_0000_0000_0001;
        const ulong layoutFingerprint = 0xA6C1_0000_0000_0002;
        const string typeName = "Acacia.Engine.Tests.RegistrationReference";
        ScriptReferenceRuntime.RegisterFactory(
            typeId,
            layoutFingerprint,
            typeName,
            static () => new RegistrationReference());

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
            "field_map.bin");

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
            "field_map.bin");

        ScriptRuntime.ClearFieldMapCandidatePaths();
        ScriptRuntime.AddFieldMapCandidatePath(path);
        var fullPath = Path.GetFullPath(path);

        Assert.Equal(fullPath, Environment.GetEnvironmentVariable("ACACIA_MANAGED_FIELD_MAP_PATH"));
        Assert.Equal(fullPath, GetFieldMapCandidatePaths()[0]);

        ScriptRuntime.ClearFieldMapCandidatePaths();
        Assert.Null(Environment.GetEnvironmentVariable("ACACIA_MANAGED_FIELD_MAP_PATH"));
    }

#if ACACIA_EDITOR
    [Fact]
    public void GameplayAssemblyLoaderPinsAcaciaEngineReferencesToHostAssembly()
    {
        var requested = new AssemblyName("Acacia.Engine, Version=999.0.0.0, Culture=neutral, PublicKeyToken=null");

        Assert.Same(
            typeof(ScriptRuntime).Assembly,
            GameplayAssemblyLoader.ResolveHostAssemblyOverrideForTesting(requested));
    }

    [Fact]
    public void GameplayAssemblyLoaderNeverReusesCollectibleDependencies()
    {
        AssemblyBuilder collectible = AssemblyBuilder.DefineDynamicAssembly(
            new AssemblyName($"AcaciaCollectibleDependency{Guid.NewGuid():N}"),
            AssemblyBuilderAccess.RunAndCollect);
        _ = collectible.DefineDynamicModule("Main");

        Assert.True(collectible.IsCollectible);
        Assert.Null(GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(
            collectible.GetName()));
        Assert.Same(
            typeof(ScriptRuntime).Assembly,
            GameplayAssemblyLoader.FindReusableLoadedAssemblyForTesting(
                typeof(ScriptRuntime).Assembly.GetName()));
    }
#endif

    private static string[] GetFieldMapCandidatePaths()
    {
        var method = typeof(ScriptRuntime).GetMethod(
            "GetFieldMapCandidatePaths",
            BindingFlags.Static | BindingFlags.NonPublic);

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
        public string AcaciaReferenceConcreteTypeName =>
            "Acacia.Engine.Tests.RegistrationReference";
        public ulong AcaciaReferenceConcreteTypeId => TypeId;
        public ulong AcaciaReferenceExpectedLayoutId => LayoutFingerprint;
        public ulong AcaciaReferenceLayoutHash => LayoutFingerprint;
        public ReadOnlyMemory<byte> AcaciaReferenceFixedBytes => ReadOnlyMemory<byte>.Empty;
        public IReadOnlyList<KeyValuePair<string, ReadOnlyMemory<byte>>>
            AcaciaReferenceDynamicFields => Array.Empty<KeyValuePair<string, ReadOnlyMemory<byte>>>();
        public IReadOnlyList<ScriptReferenceCapturedDynamicField>
            AcaciaReferenceDynamicFieldRecords => Array.Empty<ScriptReferenceCapturedDynamicField>();
        public IReadOnlyList<IAcaciaReferenceObject?> AcaciaReferenceChildren =>
            Array.Empty<IAcaciaReferenceObject?>();

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
        {
        }

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Bind(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }

        public void InvalidateAcaciaReference(
            ulong entityBits,
            ulong tableOwnerId,
            ulong referenceId,
            ulong typeId,
            ulong layoutId)
        {
            _attachment = _attachment.Invalidate(
                entityBits,
                tableOwnerId,
                referenceId,
                typeId,
                layoutId);
        }
    }
}
