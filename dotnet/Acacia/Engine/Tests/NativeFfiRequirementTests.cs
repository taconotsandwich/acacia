using System.Text.RegularExpressions;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class NativeFfiRequirementTests
{
    [Theory]
    [InlineData(null)]
    [InlineData("0")]
    public void OptionalPolicy_ReturnsFalseForUnavailableProbe(string? setting)
    {
        bool invoked = false;

        bool available = NativeFfiRequirement.Evaluate(
            setting,
            "test-capability",
            () =>
            {
                invoked = true;
                return Failure(NativeFfiProbeFailure.LibraryNotFound);
            });

        Assert.True(invoked);
        Assert.False(available);
    }

    [Fact]
    public void RequiredPolicy_ThrowsForEveryProbeFailure()
    {
        foreach (NativeFfiProbeFailure failure
            in Enum.GetValues<NativeFfiProbeFailure>())
        {
            NativeFfiRequirementException error =
                Assert.Throws<NativeFfiRequirementException>(
                    () => NativeFfiRequirement.Evaluate(
                        "1",
                        "test-capability",
                        () => Failure(failure)));

            Assert.Equal(
                NativeFfiRequirement.RequiredUnavailableCode,
                error.DiagnosticCode);
            Assert.Contains(
                $"failure={failure}",
                error.Message,
                StringComparison.Ordinal);
            Assert.Contains(
                "selected='/repo/target/debug/libacacia_runtime.test'",
                error.Message);
            Assert.Contains(
                "attempted_paths=['/repo/target/debug/libacacia_runtime.test'",
                error.Message);
            Assert.Contains("export='acacia_test_export'", error.Message);
            Assert.Contains("injected probe failure", error.Message);
        }
    }

    [Theory]
    [InlineData("")]
    [InlineData("true")]
    [InlineData("01")]
    [InlineData(" 1")]
    [InlineData("1 ")]
    [InlineData("-1")]
    public void InvalidPolicy_FailsClosedBeforeRunningProbe(string setting)
    {
        bool invoked = false;

        NativeFfiRequirementException error = Assert.Throws<NativeFfiRequirementException>(
            () => NativeFfiRequirement.Evaluate(
                setting,
                "test-capability",
                () =>
                {
                    invoked = true;
                    return Success();
                }));

        Assert.False(invoked);
        Assert.Equal(NativeFfiRequirement.InvalidPolicyCode, error.DiagnosticCode);
        Assert.Contains(
            "must be exactly unset, '0', or '1'",
            error.Message,
            StringComparison.Ordinal);
    }

    [Fact]
    public void RequiredFailure_EscapesControlCharactersInDiagnostics()
    {
        NativeFfiRequirementException error = Assert.Throws<NativeFfiRequirementException>(
            () => NativeFfiRequirement.Evaluate(
                "1",
                "test-capability",
                () => NativeFfiProbeResult.Unavailable(
                    NativeFfiProbeFailure.ProbeFailed,
                    "test-capability",
                    "/repo/runtime",
                    ["/repo/runtime"],
                    "acacia_test_export",
                    "native detail\0\t\r\n")));

        Assert.Contains(
            "detail='native detail\\0\\t\\r\\n'",
            error.Message,
            StringComparison.Ordinal);
        Assert.DoesNotContain("\0", error.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("0")]
    [InlineData("1")]
    public void AvailableProbe_RunsUnderEveryValidPolicy(string? setting)
    {
        Assert.True(NativeFfiRequirement.Evaluate(
            setting,
            "test-capability",
            Success));
    }

    [Fact]
    public void Locator_SelectsDebugByContractEvenWhenOtherCopiesAreNewer()
    {
        string root = Path.Combine(
            Path.GetTempPath(),
            $"acacia-native-ffi-locator-{Guid.NewGuid():N}");
        string assemblyDirectory = Path.Combine(
            root,
            "dotnet",
            "Acacia",
            "Engine",
            "Tests",
            "bin",
            "Debug",
            "net10.0");
        string debugPath = Path.Combine(
            root,
            "target",
            "debug",
            "libacacia_runtime.test");
        string releasePath = Path.Combine(
            root,
            "target",
            "release",
            "libacacia_runtime.test");
        string stagedPath = Path.Combine(
            assemblyDirectory,
            "libacacia_runtime.test");

        try
        {
            Directory.CreateDirectory(assemblyDirectory);
            Directory.CreateDirectory(Path.GetDirectoryName(debugPath)!);
            Directory.CreateDirectory(Path.GetDirectoryName(releasePath)!);
            File.WriteAllText(Path.Combine(root, "Cargo.toml"), "[workspace]");
            File.WriteAllText(debugPath, "debug");
            File.WriteAllText(releasePath, "release");
            File.WriteAllText(stagedPath, "staged");
            File.SetLastWriteTimeUtc(debugPath, DateTime.UtcNow.AddDays(-2));
            File.SetLastWriteTimeUtc(releasePath, DateTime.UtcNow.AddDays(2));
            File.SetLastWriteTimeUtc(stagedPath, DateTime.UtcNow.AddDays(3));

            NativeFfiLibraryLocation location = NativeFfiLibraryLocator.Locate(
                assemblyDirectory,
                "libacacia_runtime.test",
                File.Exists);

            Assert.Equal(debugPath, location.SelectedPath);
            Assert.Equal([debugPath], location.AttemptedPaths);
        }
        finally
        {
            if (Directory.Exists(root))
                Directory.Delete(root, recursive: true);
        }
    }

    [Fact]
    public void RuntimeProbe_ReportsEveryAttemptWhenNoLibraryExists()
    {
        ProbeFixture fixture = new();
        fixture.NativeLibrary.MainProgramHandle = IntPtr.Zero;

        NativeFfiRuntimeState state = fixture.Probe(hasDebugLibrary: false);

        Assert.False(state.Bootstrap.IsAvailable);
        Assert.Equal(
            NativeFfiProbeFailure.LibraryNotFound,
            state.Bootstrap.Failure);
        Assert.Equal(
            [fixture.DebugPath],
            state.Bootstrap.AttemptedPaths);
        Assert.Null(state.Bootstrap.SelectedPath);
    }

    [Fact]
    public void RuntimeProbe_PreservesExactLoadFailure()
    {
        ProbeFixture fixture = new();
        fixture.NativeLibrary.LoadError = new BadImageFormatException("wrong architecture");

        NativeFfiRuntimeState state = fixture.Probe();

        Assert.False(state.Bootstrap.IsAvailable);
        Assert.Equal(
            NativeFfiProbeFailure.LibraryLoadFailed,
            state.Bootstrap.Failure);
        Assert.Equal(fixture.DebugPath, state.Bootstrap.SelectedPath);
        Assert.Contains(
            "System.BadImageFormatException: wrong architecture",
            state.Bootstrap.Detail,
            StringComparison.Ordinal);
    }

    [Fact]
    public void RuntimeProbe_PreservesMissingBootstrapExport()
    {
        ProbeFixture fixture = new();

        NativeFfiRuntimeState state = fixture.Probe();

        Assert.False(state.Bootstrap.IsAvailable);
        Assert.Equal(NativeFfiProbeFailure.ExportMissing, state.Bootstrap.Failure);
        Assert.Equal(
            NativeFfiRuntimeProbe.BootstrapExport,
            state.Bootstrap.ExportName);
    }

    [Fact]
    public void RuntimeProbe_PreservesExportProbeException()
    {
        ProbeFixture fixture = new();
        fixture.NativeLibrary.ExportErrors[NativeFfiRuntimeProbe.BootstrapExport] =
            new InvalidOperationException("probe exploded");

        NativeFfiRuntimeState state = fixture.Probe();

        Assert.False(state.Bootstrap.IsAvailable);
        Assert.Equal(NativeFfiProbeFailure.ProbeFailed, state.Bootstrap.Failure);
        Assert.Contains(
            "System.InvalidOperationException: probe exploded",
            state.Bootstrap.Detail,
            StringComparison.Ordinal);
    }

    [Fact]
    public void CapabilityProbe_ReportsTheExactMissingExport()
    {
        ProbeFixture fixture = new();
        fixture.NativeLibrary.Exports.Add(NativeFfiRuntimeProbe.BootstrapExport);
        NativeFfiRuntimeState state = fixture.Probe();

        NativeFfiProbeResult capability = state.ProbeExports(
            "collections",
            [
                "acacia_collections_spatial_map_new",
                "acacia_collections_spatial_map_insert",
            ],
            fixture.NativeLibrary);

        Assert.False(capability.IsAvailable);
        Assert.Equal(NativeFfiProbeFailure.ExportMissing, capability.Failure);
        Assert.Equal("acacia_collections_spatial_map_new", capability.ExportName);
        Assert.Equal(fixture.DebugPath, capability.SelectedPath);
        Assert.Contains(
            "'acacia_collections_spatial_map_new', " +
            "'acacia_collections_spatial_map_insert'",
            capability.Detail,
            StringComparison.Ordinal);
    }

    [Fact]
    public void CapabilityProbe_RejectsVacuousOrDuplicateExportContracts()
    {
        ProbeFixture fixture = new();
        fixture.NativeLibrary.Exports.Add(NativeFfiRuntimeProbe.BootstrapExport);
        NativeFfiRuntimeState state = fixture.Probe();
        IReadOnlyList<string>[] invalidContracts =
        [
            Array.Empty<string>(),
            [""],
            ["acacia_test_export", "acacia_test_export"],
        ];

        foreach (IReadOnlyList<string> exports in invalidContracts)
        {
            NativeFfiRequirementException error =
                Assert.Throws<NativeFfiRequirementException>(
                    () => state.ProbeExports(
                        "test-capability",
                        exports,
                        fixture.NativeLibrary));

            Assert.Equal(NativeFfiRequirement.InvalidProbeCode, error.DiagnosticCode);
        }
    }

    [Fact]
    public void RuntimeAndCapabilityProbes_SucceedWithRequiredExports()
    {
        ProbeFixture fixture = new();
        fixture.NativeLibrary.Exports.UnionWith(
            [
                NativeFfiRuntimeProbe.BootstrapExport,
                "acacia_collections_spatial_map_new",
            ]);
        NativeFfiRuntimeState state = fixture.Probe();

        NativeFfiProbeResult capability = state.ProbeExports(
            "collections",
            ["acacia_collections_spatial_map_new"],
            fixture.NativeLibrary);

        Assert.True(state.Bootstrap.IsAvailable);
        Assert.True(capability.IsAvailable);
        Assert.Equal(fixture.DebugPath, state.SelectedPath);
        Assert.Equal(fixture.NativeLibrary.LoadedHandle, state.Handle);
    }

    [Fact]
    public void EveryNativeFfiGuard_IsCoveredByTheCentralPolicy()
    {
        string testsDirectory = LocateTestsDirectory();
        string sources = string.Join(
            "\n",
            Directory.EnumerateFiles(testsDirectory, "*.cs", SearchOption.AllDirectories)
                .Where(path => !IsBuildOutput(testsDirectory, path))
                .Where(path => !path.EndsWith(
                    nameof(NativeFfiRequirementTests) + ".cs",
                    StringComparison.Ordinal))
                .Order(StringComparer.Ordinal)
                .Select(File.ReadAllText));

        Assert.Equal(
            3,
            Count(sources, @"if \(!CollectionsFfiAvailability\.\w+IsAvailable\) return;"));
        Assert.Equal(
            31,
            Count(sources, @"if \(!TiledNavMeshFfiAvailability\.\w+IsAvailable\) return;"));
        Assert.Equal(
            1,
            Count(sources, @"if \(!TimelineFfiAvailability\.IsAvailable\) return;"));
        Assert.Equal(6, Count(sources, @"if \(!NativeAvailable\)"));
        Assert.Equal(
            4,
            Count(sources, @"if \(!NativeFfiFixture\.IsAvailable\("));
        Assert.Equal(
            2,
            Count(sources, @"if \(!NativePluginFixture\.TryPrepare\("));
        Assert.Equal(
            1,
            Count(
                sources,
                @"(?s)if \(NativeFfiFixture\.SelectedPath is null\)\s*\{" +
                @".*?TimelineFfiAvailability\.IsAvailable.*?return;.*?\}"));

        Assert.DoesNotContain(
            "NativeFfiFixture.LoadedHandle == IntPtr.Zero",
            sources,
            StringComparison.Ordinal);
        Assert.DoesNotContain("AcaciaFfiTestHost", sources, StringComparison.Ordinal);
        Assert.DoesNotContain("GetLastWriteTime", sources, StringComparison.Ordinal);
        Assert.DoesNotContain("Assert.True(true)", sources, StringComparison.Ordinal);
        Assert.DoesNotContain("TryBuildFixture", sources, StringComparison.Ordinal);
        Assert.DoesNotContain(
            "TwoProcess_PingPong_TenRoundTrips",
            sources,
            StringComparison.Ordinal);
    }

    private static NativeFfiProbeResult Success() =>
        NativeFfiProbeResult.Available(
            "test-capability",
            "/repo/target/debug/libacacia_runtime.test",
            ["/repo/target/debug/libacacia_runtime.test"],
            "acacia_test_export");

    private static NativeFfiProbeResult Failure(NativeFfiProbeFailure failure) =>
        NativeFfiProbeResult.Unavailable(
            failure,
            "test-capability",
            "/repo/target/debug/libacacia_runtime.test",
            [
                "/repo/target/debug/libacacia_runtime.test",
                "/repo/target/release/libacacia_runtime.test",
            ],
            "acacia_test_export",
            "injected probe failure");

    private static int Count(string source, string pattern) =>
        Regex.Matches(
            source,
            pattern,
            RegexOptions.CultureInvariant).Count;

    private static bool IsBuildOutput(string testsDirectory, string path)
    {
        string relative = Path.GetRelativePath(testsDirectory, path);
        string firstSegment = relative.Split(
            [Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar],
            2)[0];
        return string.Equals(firstSegment, "bin", StringComparison.Ordinal)
            || string.Equals(firstSegment, "obj", StringComparison.Ordinal);
    }

    private static string LocateTestsDirectory()
    {
        DirectoryInfo? cursor = new(AppContext.BaseDirectory);
        while (cursor is not null)
        {
            string project = Path.Combine(cursor.FullName, "Acacia.Engine.Tests.csproj");
            if (File.Exists(project))
                return cursor.FullName;
            cursor = cursor.Parent;
        }

        throw new DirectoryNotFoundException(
            $"Could not locate Acacia.Engine.Tests.csproj above '{AppContext.BaseDirectory}'.");
    }

    private sealed class ProbeFixture
    {
        private readonly string _root = Path.Combine(
            Path.GetTempPath(),
            $"acacia-native-ffi-probe-{Guid.NewGuid():N}");

        internal ProbeFixture()
        {
            AssemblyDirectory = Path.Combine(_root, "tests", "bin", "net10.0");
            DebugPath = Path.Combine(
                _root,
                "target",
                "debug",
                "libacacia_runtime.test");
            ReleasePath = Path.Combine(
                _root,
                "target",
                "release",
                "libacacia_runtime.test");
        }

        internal string AssemblyDirectory { get; }

        internal string DebugPath { get; }

        internal string ReleasePath { get; }

        internal FakeNativeLibraryProbe NativeLibrary { get; } = new();

        internal NativeFfiRuntimeState Probe(bool hasDebugLibrary = true)
        {
            string cargoToml = Path.Combine(_root, "Cargo.toml");
            return NativeFfiRuntimeProbe.Probe(
                AssemblyDirectory,
                "libacacia_runtime.test",
                path =>
                    string.Equals(path, cargoToml, StringComparison.Ordinal)
                    || hasDebugLibrary
                        && string.Equals(path, DebugPath, StringComparison.Ordinal),
                NativeLibrary);
        }
    }

    private sealed class FakeNativeLibraryProbe : INativeLibraryProbe
    {
        internal IntPtr LoadedHandle { get; set; } = new(17);

        internal IntPtr MainProgramHandle { get; set; } = new(23);

        internal Exception? LoadError { get; set; }

        internal HashSet<string> Exports { get; } = new(StringComparer.Ordinal);

        internal Dictionary<string, Exception> ExportErrors { get; } =
            new(StringComparer.Ordinal);

        public IntPtr Load(string path)
        {
            if (LoadError is not null)
                throw LoadError;
            return LoadedHandle;
        }

        public IntPtr GetMainProgramHandle() => MainProgramHandle;

        public bool TryGetExport(
            IntPtr handle,
            string exportName,
            out IntPtr address)
        {
            if (ExportErrors.TryGetValue(exportName, out Exception? error))
                throw error;

            bool available = Exports.Contains(exportName);
            address = available ? new IntPtr(31) : IntPtr.Zero;
            return available;
        }
    }
}
