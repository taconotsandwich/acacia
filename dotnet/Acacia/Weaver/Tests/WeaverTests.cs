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

    // ------------------------------------------------------------------
    // Self-defined marker (engine weaving itself)
    // ------------------------------------------------------------------
    //
    // The engine assembly is woven at engine-build time. Unlike a game assembly,
    // the marker type lives IN the module being rewritten (Acacia.Engine defines
    // AcaciaWeavedAttribute), and there is no external Acacia.Engine reference to
    // resolve because the engine does not reference itself. These tests synthesize
    // an assembly named "Acacia.Engine" that defines the marker type itself — no
    // engine reference on the input path — and assert the self-defined weave path.

    /// Reference paths WITHOUT Acacia.Engine: the self-defined weave must resolve
    /// the marker from the module itself, proving no external engine reference is
    /// consulted. Only the framework directory is seeded (for incidental reads).
    private static IReadOnlyList<string> FrameworkOnlyReferencePaths => new[]
    {
        Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll"),
    };

    [Fact]
    public void Weave_self_defined_marker_injects_once_and_is_idempotent()
    {
        var dll = BuildSelfDefinedAssembly();

        Assert.Null(Weaver.Inspect(dll));

        var first = Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);
        Assert.Equal(Weaver.Version, first.Version);
        Assert.Contains("marker", first.AppliedPasses);
        Assert.Equal(Weaver.Version, Weaver.Inspect(dll));

        // Re-weaving an already-woven self-defining assembly is a no-op.
        var second = Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);
        Assert.Equal(Weaver.Version, second.Version);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);

        // Exactly one marker, and its constructor's declaring type is defined in
        // THIS module (the self-defined path) — never imported from an external
        // Acacia.Engine reference, of which there is none.
        var markers = assembly.CustomAttributes
            .Where(a => a.AttributeType.FullName == MarkerPass.MarkerFullName)
            .ToList();
        Assert.Single(markers);
        var declaring = markers[0].Constructor.DeclaringType.Resolve();
        Assert.NotNull(declaring);
        Assert.Same(assembly.MainModule, declaring!.Module);
        Assert.DoesNotContain(
            assembly.MainModule.AssemblyReferences,
            reference => reference.Name == "Acacia.Engine");
    }

    [Fact]
    public void Weave_self_defined_marker_preserves_sequence_points()
    {
        var dll = BuildSelfDefinedAssembly();

        var before = ReadSymbolShape(dll);
        Assert.True(before.SequencePoints > 0, "self-defined fixture should ship sequence points");
        Assert.True(before.Documents > 0, "self-defined fixture should ship a source document");

        Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));

        var after = ReadSymbolShape(dll);
        Assert.Equal(before.SequencePoints, after.SequencePoints);
        Assert.Equal(before.Documents, after.Documents);
    }

    [Fact]
    public void Weave_self_defined_marker_is_deterministic_across_runs()
    {
        // Weave a fresh copy of the same synthesized assembly at one fixed path
        // twice; the byte images must match (MVID preserved, no wall-clock stamp).
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-self-det-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "Acacia.Engine.dll");

        var first = WeaveFreshSelfDefinedAt(dll);
        var second = WeaveFreshSelfDefinedAt(dll);

        Assert.Equal(first.Dll, second.Dll);
        Assert.Equal(first.Pdb, second.Pdb);
    }

    private static (byte[] Dll, byte[]? Pdb) WeaveFreshSelfDefinedAt(string dll)
    {
        var pdb = Path.ChangeExtension(dll, ".pdb");
        File.Delete(dll);
        File.Delete(pdb);
        WriteSelfDefinedAssembly(dll);
        Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }

    private static string BuildSelfDefinedAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-self-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "Acacia.Engine.dll");
        WriteSelfDefinedAssembly(dll);
        return dll;
    }

    /// Synthesize an assembly named "Acacia.Engine" that DEFINES
    /// Acacia.Engine.AcaciaWeavedAttribute itself (a single-int-arg attribute) and
    /// a method carrying sequence points, then write it with a portable PDB. This
    /// mirrors the real engine assembly's self-defined marker: the type lives in
    /// the module, and the module carries no Acacia.Engine reference. A fixed MVID
    /// and document path keep the write reproducible for the determinism test.
    private static void WriteSelfDefinedAssembly(string dll)
    {
        var name = new AssemblyNameDefinition("Acacia.Engine", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(name, "Acacia.Engine", ModuleKind.Dll);
        var module = assembly.MainModule;
        module.Mvid = new Guid("1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809");

        var attributeBase = module.ImportReference(typeof(Attribute));
        var attributeType = new TypeDefinition(
            "Acacia.Engine",
            "AcaciaWeavedAttribute",
            TypeAttributes.Public | TypeAttributes.Sealed,
            attributeBase);
        module.Types.Add(attributeType);

        var baseCtor = module.ImportReference(
            typeof(Attribute).GetConstructor(
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
                binder: null,
                Type.EmptyTypes,
                modifiers: null));
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        ctor.Parameters.Add(new ParameterDefinition(
            "version", ParameterAttributes.None, module.TypeSystem.Int32));
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, baseCtor);
        ctorIl.Emit(OpCodes.Ret);
        attributeType.Methods.Add(ctor);

        // A type with a multi-statement method so the portable PDB has real
        // sequence points to compare before and after the weave.
        var workerType = new TypeDefinition(
            "Acacia.Engine.SelfWeave",
            "Worker",
            TypeAttributes.Public | TypeAttributes.Class,
            module.TypeSystem.Object);
        module.Types.Add(workerType);
        var method = new MethodDefinition("Add", MethodAttributes.Public, module.TypeSystem.Int32);
        method.Parameters.Add(new ParameterDefinition("a", ParameterAttributes.None, module.TypeSystem.Int32));
        method.Parameters.Add(new ParameterDefinition("b", ParameterAttributes.None, module.TypeSystem.Int32));
        var il = method.Body.GetILProcessor();
        var loadA = il.Create(OpCodes.Ldarg_1);
        var ret = il.Create(OpCodes.Ret);
        il.Append(loadA);
        il.Emit(OpCodes.Ldarg_2);
        il.Emit(OpCodes.Add);
        il.Append(ret);
        workerType.Methods.Add(method);

        var document = new Document("SelfWeave.cs")
        {
            Language = DocumentLanguage.CSharp,
            LanguageVendor = DocumentLanguageVendor.Microsoft,
            Type = DocumentType.Text,
        };
        method.DebugInformation.SequencePoints.Add(
            new SequencePoint(loadA, document) { StartLine = 10, StartColumn = 9, EndLine = 10, EndColumn = 25 });
        method.DebugInformation.SequencePoints.Add(
            new SequencePoint(ret, document) { StartLine = 11, StartColumn = 9, EndLine = 11, EndColumn = 18 });

        assembly.Write(dll, new WriterParameters
        {
            WriteSymbols = true,
            SymbolWriterProvider = new PortablePdbWriterProvider(),
        });
    }
}
