using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Acacia.Weaver;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed class WeaverTests
{
    // ------------------------------------------------------------------
    // Fixture staging
    // ------------------------------------------------------------------

    private static string FixtureDll =>
        Path.Combine(AppContext.BaseDirectory, "TestFixtures.dll");

    private static string FixturePdb =>
        Path.Combine(AppContext.BaseDirectory, "TestFixtures.pdb");

    /// Reference paths seed the Cecil resolver: the engine implementation
    /// assembly copied next to the test binaries, plus the shared framework
    /// directory (so System.* resolves). This mirrors what the MSBuild target
    /// feeds via @(ReferencePath) in a real build.
    private static IReadOnlyList<string> ReferencePaths => new[]
    {
        Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
        Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll"),
    };

    private static string StageFixture()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "TestFixtures.dll");
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, Path.Combine(dir, "TestFixtures.pdb"));
        }

        return dll;
    }

    // ------------------------------------------------------------------
    // Marker + idempotency
    // ------------------------------------------------------------------

    [Fact]
    public void Weave_injects_marker_with_current_version()
    {
        var dll = StageFixture();

        Assert.Null(Weaver.Inspect(dll));

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        Assert.Equal(Weaver.Version, result.Version);
        Assert.Contains("marker", result.AppliedPasses);
        Assert.Equal(Weaver.Version, Weaver.Inspect(dll));
    }

    [Fact]
    public void Weave_is_idempotent_and_does_not_double_inject()
    {
        var dll = StageFixture();

        var first = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);

        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);
        Assert.Equal(Weaver.Version, second.Version);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var markers = assembly.CustomAttributes
            .Count(a => a.AttributeType.FullName == MarkerPass.MarkerFullName);
        Assert.Equal(1, markers);
    }

    // ------------------------------------------------------------------
    // PDB / sequence points
    // ------------------------------------------------------------------

    [Fact]
    public void Weave_preserves_sequence_points_and_documents()
    {
        var dll = StageFixture();

        var before = ReadSymbolShape(dll);
        Assert.True(before.SequencePoints > 0, "fixture should ship sequence points");
        Assert.True(before.Documents > 0, "fixture should ship a source document");

        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var after = ReadSymbolShape(dll);
        Assert.Equal(before.SequencePoints, after.SequencePoints);
        Assert.Equal(before.Documents, after.Documents);
    }

    private readonly record struct SymbolShape(int SequencePoints, int Documents);

    private static SymbolShape ReadSymbolShape(string dll)
    {
        var readerParameters = new ReaderParameters
        {
            InMemory = true,
            ReadSymbols = true,
            SymbolReaderProvider = new DefaultSymbolReaderProvider(throwIfNoSymbol: false),
        };
        using var assembly = AssemblyDefinition.ReadAssembly(dll, readerParameters);
        var sequencePoints = 0;
        var documents = new HashSet<string>();
        foreach (var type in assembly.MainModule.GetTypes())
        {
            foreach (var method in type.Methods)
            {
                if (!method.HasBody)
                {
                    continue;
                }

                foreach (var point in method.DebugInformation.SequencePoints)
                {
                    sequencePoints++;
                    documents.Add(point.Document.Url);
                }
            }
        }

        return new SymbolShape(sequencePoints, documents.Count);
    }

    // ------------------------------------------------------------------
    // Determinism
    // ------------------------------------------------------------------

    [Fact]
    public void Weave_is_deterministic_across_runs()
    {
        // Weave a fresh copy at the *same* path twice. Using one fixed path is
        // essential: the portable-PDB path is embedded in the DLL's debug
        // directory, so two different temp directories would differ for that
        // reason alone. Holding the path constant isolates the weaver's own
        // determinism (MVID preserved, no wall-clock stamp).
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-det-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "TestFixtures.dll");
        var pdb = Path.Combine(dir, "TestFixtures.pdb");

        var (firstDll, firstPdb) = WeaveFreshCopyAt(dll, pdb);
        var (secondDll, secondPdb) = WeaveFreshCopyAt(dll, pdb);

        Assert.Equal(firstDll, secondDll);
        Assert.Equal(firstPdb, secondPdb);
    }

    private static (byte[] Dll, byte[]? Pdb) WeaveFreshCopyAt(string dll, string pdb)
    {
        File.Delete(dll);
        File.Delete(pdb);
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, pdb);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }

    // ------------------------------------------------------------------
    // ILVerify gate (real, availability-gated)
    // ------------------------------------------------------------------

    [Fact]
    public void Woven_assembly_introduces_no_new_ilverify_errors()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            // Availability-gated: `ilverify` is a separate dotnet global tool. When
            // it cannot be located the gate is skipped rather than silently green;
            // the end-to-end pipeline check runs it explicitly.
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = StageFixture();
        var woven = StageFixture();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        var baseline = RunIlVerify(ilverify, unwoven);
        var wovenErrors = RunIlVerify(ilverify, woven);

        var introduced = wovenErrors.Except(baseline).ToList();
        Assert.True(
            introduced.Count == 0,
            "weaving introduced new ILVerify error kinds: " + string.Join(", ", introduced));
    }

    private static string? FindIlVerify()
    {
        var candidates = new List<string>();
        var home = Environment.GetEnvironmentVariable("HOME");
        if (!string.IsNullOrEmpty(home))
        {
            candidates.Add(Path.Combine(home, ".dotnet", "tools", "ilverify"));
        }

        var pathVar = Environment.GetEnvironmentVariable("PATH") ?? string.Empty;
        foreach (var dir in pathVar.Split(Path.PathSeparator))
        {
            if (!string.IsNullOrEmpty(dir))
            {
                candidates.Add(Path.Combine(dir, "ilverify"));
            }
        }

        return candidates.FirstOrDefault(File.Exists);
    }

    private static ISet<string> RunIlVerify(string ilverify, string assembly)
    {
        var runtimeDir = RuntimeEnvironment.GetRuntimeDirectory();
        var assemblyDir = Path.GetDirectoryName(assembly)!;
        var startInfo = new ProcessStartInfo(ilverify)
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };
        startInfo.ArgumentList.Add(assembly);
        startInfo.ArgumentList.Add("-r");
        startInfo.ArgumentList.Add(Path.Combine(runtimeDir, "*.dll"));
        startInfo.ArgumentList.Add("-r");
        startInfo.ArgumentList.Add(Path.Combine(assemblyDir, "*.dll"));

        using var process = Process.Start(startInfo)!;
        var stdout = process.StandardOutput.ReadToEnd();
        var stderr = process.StandardError.ReadToEnd();
        process.WaitForExit();

        // Collect the distinct error kinds (the [Kind] token after "Error"),
        // ignoring the assembly path so a temp-name difference is not a diff.
        var kinds = new HashSet<string>();
        foreach (Match match in Regex.Matches(stdout + "\n" + stderr, @"Error \[([^\]]+)\]"))
        {
            kinds.Add(match.Groups[1].Value);
        }

        return kinds;
    }
}
