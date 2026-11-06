using System.Diagnostics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class PluginErrorOwnershipTests
{
    [Fact]
    public void CachedGetter_ReleasesItsLibraryOnEachRetirement()
    {
        if (!OperatingSystem.IsLinux())
            return;

        using var fixture = new ErrorLibraryFixture(exportGetter: true);
        for (int cycle = 0; cycle < 3; cycle++)
        {
            NativeLibraryResolver.RegisterPluginLibrary(fixture.Name, fixture.LibraryPath);
            Assert.Equal("ownership fixture error", PluginError.GetLastError(fixture.Name));
            Assert.Equal("ownership fixture error", PluginError.GetLastError(fixture.Name));
            Assert.Equal(cycle, fixture.UnloadCount);

            NativeLibraryResolver.UnregisterPluginLibrary(fixture.Name);
            Assert.Equal(cycle + 1, fixture.UnloadCount);
            Assert.Null(PluginError.GetLastError(fixture.Name));
        }
    }

    [Fact]
    public void MissingGetter_ReleasesTheLibraryBeforeCachingTheMiss()
    {
        if (!OperatingSystem.IsLinux())
            return;

        using var fixture = new ErrorLibraryFixture(exportGetter: false);
        for (int cycle = 0; cycle < 3; cycle++)
        {
            NativeLibraryResolver.RegisterPluginLibrary(fixture.Name, fixture.LibraryPath);
            Assert.Null(PluginError.GetLastError(fixture.Name));
            Assert.Equal(cycle + 1, fixture.UnloadCount);
            Assert.Null(PluginError.GetLastError(fixture.Name));
            Assert.Equal(cycle + 1, fixture.UnloadCount);
        }
    }

    [Fact]
    public async Task Retirement_WaitsForTheNativeGetterToReturnItsMessage()
    {
        if (!OperatingSystem.IsLinux())
            return;

        using var fixture = new ErrorLibraryFixture(exportGetter: true);
        File.WriteAllText(fixture.BlockPath, string.Empty);
        NativeLibraryResolver.RegisterPluginLibrary(fixture.Name, fixture.LibraryPath);
        Task<string?> reading = Task.Run(() => PluginError.GetLastError(fixture.Name));
        Task? retirement = null;
        try
        {
            await fixture.WaitForGetterAsync();
            var retiring = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            retirement = Task.Run(() =>
            {
                retiring.SetResult();
                NativeLibraryResolver.UnregisterPluginLibrary(fixture.Name);
            }, TestContext.Current.CancellationToken);
            await retiring.Task.WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
            await Task.Delay(100, TestContext.Current.CancellationToken);
            Assert.False(retirement.IsCompleted);
            Assert.Equal(0, fixture.UnloadCount);

            File.WriteAllText(fixture.ReleasePath, string.Empty);
            Assert.Equal("ownership fixture error", await reading.WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken));
            await retirement.WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
            Assert.Equal(1, fixture.UnloadCount);
        }
        finally
        {
            File.WriteAllText(fixture.ReleasePath, string.Empty);
            await reading.WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
            if (retirement is not null)
                await retirement.WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
        }
    }

    private sealed class ErrorLibraryFixture : IDisposable
    {
        private readonly string directory = Path.Combine(
            Path.GetTempPath(), $"acacia-plugin-error-{Guid.NewGuid():N}");

        internal string Name { get; } = $"error_ownership_{Guid.NewGuid():N}";
        internal string LibraryPath => Path.Combine(directory, "libownership.so");
        internal string BlockPath => Path.Combine(directory, "block");
        internal string ReleasePath => Path.Combine(directory, "release");
        private string EnteredPath => Path.Combine(directory, "entered");
        private string UnloadedPath => Path.Combine(directory, "unloaded");
        internal int UnloadCount => File.Exists(UnloadedPath) ? File.ReadAllLines(UnloadedPath).Length : 0;

        internal ErrorLibraryFixture(bool exportGetter)
        {
            Directory.CreateDirectory(directory);
            try
            {
                string sourcePath = Path.Combine(directory, "ownership.c");
                File.WriteAllText(sourcePath, $$"""
                    #include <stdio.h>
                    #include <unistd.h>

                    __attribute__((destructor)) static void record_unload(void) {
                        FILE *marker = fopen({{CString(UnloadedPath)}}, "a");
                        if (marker) {
                            fputs("unloaded\n", marker);
                            fclose(marker);
                        }
                    }

                    #ifdef EXPOSE_GETTER
                    const char *acacia_plugin_get_last_error(void) {
                        if (access({{CString(BlockPath)}}, F_OK) == 0) {
                            FILE *entered = fopen({{CString(EnteredPath)}}, "w");
                            if (entered) fclose(entered);
                            for (int attempt = 0; attempt < 10000; attempt++) {
                                if (access({{CString(ReleasePath)}}, F_OK) == 0) break;
                                usleep(1000);
                            }
                        }
                        return "ownership fixture error";
                    }
                    #endif
                    """);
                var startInfo = new ProcessStartInfo("cc")
                {
                    RedirectStandardOutput = true,
                    RedirectStandardError = true,
                    UseShellExecute = false,
                };
                startInfo.ArgumentList.Add("-shared");
                startInfo.ArgumentList.Add("-fPIC");
                if (exportGetter)
                    startInfo.ArgumentList.Add("-DEXPOSE_GETTER");
                startInfo.ArgumentList.Add(sourcePath);
                startInfo.ArgumentList.Add("-o");
                startInfo.ArgumentList.Add(LibraryPath);
                using Process process = Process.Start(startInfo)
                    ?? throw new InvalidOperationException("native ownership fixture compiler did not start");
                Task<string> stdout = process.StandardOutput.ReadToEndAsync();
                Task<string> stderr = process.StandardError.ReadToEndAsync();
                if (!process.WaitForExit(30_000))
                {
                    process.Kill(entireProcessTree: true);
                    process.WaitForExit();
                    throw new TimeoutException("native ownership fixture compiler did not finish");
                }
                Assert.True(process.ExitCode == 0,
                    $"native ownership fixture failed: {stdout.GetAwaiter().GetResult()} {stderr.GetAwaiter().GetResult()}");
            }
            catch
            {
                Directory.Delete(directory, recursive: true);
                throw;
            }
        }

        internal async Task WaitForGetterAsync()
        {
            var elapsed = Stopwatch.StartNew();
            while (!File.Exists(EnteredPath) && elapsed.Elapsed < TimeSpan.FromSeconds(10))
                await Task.Delay(10);
            Assert.True(File.Exists(EnteredPath), "native getter did not enter");
        }

        public void Dispose()
        {
            NativeLibraryResolver.UnregisterPluginLibrary(Name);
            Directory.Delete(directory, recursive: true);
        }

        private static string CString(string value) =>
            "\"" + value.Replace("\\", "\\\\", StringComparison.Ordinal)
                .Replace("\"", "\\\"", StringComparison.Ordinal)
                .Replace("\r", "\\r", StringComparison.Ordinal)
                .Replace("\n", "\\n", StringComparison.Ordinal) + "\"";
    }
}
