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

    // ------------------------------------------------------------------
    // Import weave: synthesized facade + registration
    // ------------------------------------------------------------------
    //
    // The compiled TestFixtures.dll is the exact shape of a prebuilt vendor game
    // library: it references Acacia.Engine and contains concrete AcaciaScript
    // subclasses (ImportScriptFixtures.cs), but the source generator never ran
    // over it, so it has no AcaciaGeneratedModule facade and no registration. The
    // import weave must synthesize both.

    private const string PlayerFqn = "Acacia.Weaver.TestFixtures.ImportedPlayerController";
    private const string SpinnerFqn = "Acacia.Weaver.TestFixtures.ImportedSpinner";
    private const string RequiredComponentFqn = "Acacia.Weaver.TestFixtures.SampleRequiredComponent";

    private static ulong TypeIdOf(string fqn) =>
        XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fqn));

    [Fact]
    public void XxHash64_matches_reference_vectors()
    {
        // Pin the weaver's duplicated xxHash against the source generator's known
        // vectors; the facade namespace and typeIds depend on byte-for-byte parity.
        Assert.Equal(0xEF46DB3751D8E999UL, XxHash64.Hash(Array.Empty<byte>()));
        Assert.Equal(0xD24EC4F1A98C6E5BUL, XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes("a")));
    }

    [Theory]
    [InlineData("TestFixtures")]
    [InlineData("GameAssembly")]
    [InlineData("Vendor.Physics")]
    [InlineData("123-weird.name")]
    [InlineData("")]
    public void Import_facade_namespace_matches_generator_formula(string name)
    {
        // Independent reproduction of BehaviourRegistrationGenerator.ModuleFacadeNamespace
        // / SanitizeNamespaceSegment. The weaver's helper must land in the exact
        // namespace the entry generator scans for.
        string effective = string.IsNullOrEmpty(name) ? "GameAssembly" : name;
        var sanitized = new System.Text.StringBuilder(effective.Length);
        foreach (char c in effective)
        {
            sanitized.Append(char.IsLetterOrDigit(c) || c == '_' ? c : '_');
        }
        if (sanitized.Length == 0 || char.IsDigit(sanitized[0]))
        {
            sanitized.Insert(0, '_');
        }
        ulong hash = XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(effective));
        string suffix = ((uint)hash).ToString("x8", System.Globalization.CultureInfo.InvariantCulture);
        string expected = $"Acacia.Generated.Modules.{sanitized}_{suffix}";

        Assert.Equal(expected, ImportFacadeNaming.Namespace(name));
    }

    [Fact]
    public void Import_synthesizes_public_facade_in_generator_namespace()
    {
        var dll = StageFixture();

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        Assert.Contains("import-facade", result.AppliedPasses);
        Assert.Contains("marker", result.AppliedPasses);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = ImportFacadeNaming.Namespace("TestFixtures");
        var facade = assembly.MainModule.Types.SingleOrDefault(
            t => t.Name == ImportFacadeNaming.TypeName && t.Namespace == expectedNs);
        Assert.NotNull(facade);
        Assert.True(facade!.IsPublic, "facade must be public for the entry generator to see it");
        Assert.True(facade.IsAbstract && facade.IsSealed, "facade must be a static class");

        foreach (var method in new[]
        {
            "RegisterScriptsForNativeHost", "RegisterScriptFactoriesManagedOnly",
            "RegisterData", "RegisterSyncAndSerializers",
        })
        {
            var m = facade.Methods.SingleOrDefault(x => x.Name == method);
            Assert.True(m is { IsPublic: true, IsStatic: true }, $"missing public static {method}");
        }
    }

    [Fact]
    public void Import_registers_scripts_with_expected_scriptruntime_calls()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = ImportFacadeNaming.Namespace("TestFixtures");
        var facade = assembly.MainModule.Types.Single(
            t => t.Name == ImportFacadeNaming.TypeName && t.Namespace == expectedNs);

        var nativeHost = facade.Methods.Single(m => m.Name == "RegisterScriptsForNativeHost").Body.Instructions;
        var managedOnly = facade.Methods.Single(m => m.Name == "RegisterScriptFactoriesManagedOnly").Body.Instructions;

        // Two concrete scripts (ImportedPlayerController, ImportedSpinner); the
        // abstract ImportedScriptBase is excluded, and SampleFixture is not a script.
        Assert.Equal(2, CountCalls(nativeHost, "RegisterScript"));
        Assert.Equal(2, CountCalls(nativeHost, "RegisterManagedScriptFactory"));
        // RegisterScriptsForNativeHost == RegisterAll: it runs the factory loop too.
        Assert.Equal(2, CountCalls(managedOnly, "RegisterManagedScriptFactory"));
        Assert.Equal(0, CountCalls(managedOnly, "RegisterScript"));

        // Attribute-derived registration for ImportedPlayerController:
        // [ExecutionOrder(42)], [DisallowMultipleComponent], [RequireComponent(...)].
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptExecutionOrder"));
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptDisallowMultiple"));
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptRequiredComponents"));

        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(PlayerFqn))), "player typeId literal missing");
        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(SpinnerFqn))), "spinner typeId literal missing");
        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(RequiredComponentFqn))), "required-component typeId literal missing");
        Assert.True(HasLdcI4(nativeHost, 42), "execution-order literal 42 missing");

        // The runtime name argument is the fully-qualified type name.
        Assert.Contains(nativeHost, i => i.OpCode == OpCodes.Ldstr && (string)i.Operand == PlayerFqn);
    }

    [Fact]
    public void Import_data_and_sync_facade_methods_are_documented_noops()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = ImportFacadeNaming.Namespace("TestFixtures");
        var facade = assembly.MainModule.Types.Single(
            t => t.Name == ImportFacadeNaming.TypeName && t.Namespace == expectedNs);

        foreach (var name in new[] { "RegisterData", "RegisterSyncAndSerializers" })
        {
            var body = facade.Methods.Single(m => m.Name == name).Body.Instructions;
            Assert.Single(body);
            Assert.Equal(OpCodes.Ret, body[0].OpCode);
        }
    }

    [Fact]
    public void Import_emits_loud_gap_diagnostics_as_canonical_warnings()
    {
        var dll = StageFixture();
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        // ImportedPlayerController ships serialized fields (_health, Speed).
        Assert.Contains(result.Diagnostics, d => d.Contains("ACACIAIMPORT001"));
        // No AcaciaData subclasses, and every script is constructable.
        Assert.DoesNotContain(result.Diagnostics, d => d.Contains("ACACIAIMPORT002"));
        Assert.DoesNotContain(result.Diagnostics, d => d.Contains("ACACIAIMPORT003"));
        // Canonical MSBuild warning shape so the Exec task surfaces them.
        Assert.All(result.Diagnostics, d => Assert.Contains(" : warning ", d));
    }

    [Fact]
    public void Import_is_idempotent_no_duplicate_facade()
    {
        var dll = StageFixture();

        var first = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);

        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        Assert.Equal(1, assembly.MainModule.Types.Count(t => t.Name == ImportFacadeNaming.TypeName));
    }

    [Fact]
    public void Import_facade_pass_declines_when_facade_already_present()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        // Re-open the woven module and apply the pass directly, bypassing the
        // marker idempotency guard: it must decline because a facade exists.
        var directory = Path.GetDirectoryName(dll)!;
        using var resolver = new WeaverAssemblyResolver(directory, ReferencePaths);
        var readerParameters = new ReaderParameters { InMemory = true, AssemblyResolver = resolver };
        using var assembly = AssemblyDefinition.ReadAssembly(dll, readerParameters);
        var context = new WeaveContext(assembly.MainModule, Weaver.Version);

        Assert.False(new ImportFacadePass().Apply(context));
    }

    [Fact]
    public void Import_weave_is_deterministic_across_runs()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-import-det-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "TestFixtures.dll");
        var pdb = Path.Combine(dir, "TestFixtures.pdb");

        var first = ImportWeaveFreshCopyAt(dll, pdb);
        var second = ImportWeaveFreshCopyAt(dll, pdb);

        Assert.Equal(first.Dll, second.Dll);
        Assert.Equal(first.Pdb, second.Pdb);
    }

    private static (byte[] Dll, byte[]? Pdb) ImportWeaveFreshCopyAt(string dll, string pdb)
    {
        File.Delete(dll);
        File.Delete(pdb);
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, pdb);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }

    [Fact]
    public void Import_woven_assembly_introduces_no_new_ilverify_errors()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping import ILVerify gate.");
            return;
        }

        var unwoven = StageFixture();
        var woven = StageFixture();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths, Import: true));

        var baseline = RunIlVerify(ilverify, unwoven);
        var wovenErrors = RunIlVerify(ilverify, woven);

        var introduced = wovenErrors.Except(baseline).ToList();
        Assert.True(
            introduced.Count == 0,
            "import weave introduced new ILVerify error kinds: " + string.Join(", ", introduced));
    }

    // ------------------------------------------------------------------
    // Import batch: content-addressed cache + retarget plan
    // ------------------------------------------------------------------

    [Fact]
    public void Import_batch_weaves_copy_and_writes_plan_leaving_original_untouched()
    {
        var staged = StageFixture();
        Assert.Null(Weaver.Inspect(staged));

        var cacheDir = Path.Combine(Path.GetTempPath(), "acacia-import-cache-" + Guid.NewGuid().ToString("N"));
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        ImportBatch.Run(new ImportBatchOptions(new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut));

        var originals = NonEmptyLines(originalsOut);
        var wovens = NonEmptyLines(wovensOut);
        Assert.Single(originals);
        Assert.Single(wovens);
        Assert.Equal(Path.GetFullPath(staged), originals[0]);

        // The woven copy lives under the cache, is woven, and carries the facade.
        Assert.StartsWith(Path.GetFullPath(cacheDir), wovens[0]);
        Assert.NotNull(Weaver.Inspect(wovens[0]));
        using (var asm = AssemblyDefinition.ReadAssembly(wovens[0]))
        {
            Assert.Contains(asm.MainModule.Types, t => t.Name == ImportFacadeNaming.TypeName);
        }

        // The original is never mutated.
        Assert.Null(Weaver.Inspect(staged));

        // A second run is a cache hit and writes the identical plan.
        ImportBatch.Run(new ImportBatchOptions(new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut));
        Assert.Equal(wovens, NonEmptyLines(wovensOut));
    }

    [Fact]
    public void Import_batch_skips_the_engine_and_non_game_references()
    {
        var engineDll = Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll");
        var coreLib = Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll");

        var cacheDir = Path.Combine(Path.GetTempPath(), "acacia-import-skip-" + Guid.NewGuid().ToString("N"));
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        ImportBatch.Run(new ImportBatchOptions(
            new[] { engineDll, coreLib }, ReferencePaths, cacheDir, originalsOut, wovensOut));

        Assert.Empty(NonEmptyLines(originalsOut));
        Assert.Empty(NonEmptyLines(wovensOut));
    }

    // ------------------------------------------------------------------
    // Tier-1 field weave: blob-backed property rewrite
    // ------------------------------------------------------------------
    //
    // TestFixtures.dll never ran the source generator, so it carries no
    // Acacia.Generated.EcsFieldManifest and the field-weave pass no-ops on it.
    // These tests synthesize the exact post-generator shape instead: a game
    // assembly referencing the real engine, one AcaciaScript subclass with a
    // Tier-1 float field (constructor initializer plus read and write sites),
    // and the baked manifest naming that field.

    private const string MoverFqn = "Acacia.Weaver.TestFixtures.SynthesizedMover";

    [Fact]
    public void Tier1_weave_rewrites_field_to_blob_property_and_strips_ctor_store()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(MoverFqn);

        // The field is gone; a property with the field's exact name replaced it.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Speed");
        var property = Assert.Single(type.Properties, p => p.Name == "Speed");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        // Accessor IL shape: fetch the blob span, index the baked offset, and
        // read/write unaligned through it.
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteUnaligned"));

        // The constructor's field-initializer store was discarded: the blob is
        // authoritative and is not attached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(0, CountCalls(ctor.Body.Instructions, "set_Speed"));

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "get_Speed"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "set_Speed"));

        // The per-type woven-field table records name:offset:size:tag.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Speed:0:4:0", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier1_woven_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier1FixtureAssembly(withLdflda: false);
        var woven = BuildTier1FixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // Unlike the engine (which carries hand-written unsafe/FFI code), the
        // synthesized fixture is fully verifiable IL, so both sides must be
        // completely clean — the woven accessors (span local, indexer,
        // Unsafe.Read/WriteUnaligned) and the ctor's discarded initializer
        // included.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier1_weave_errors_loudly_on_ldflda_of_woven_field()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);

        // A loud error must not leave a half-woven assembly behind.
        Assert.Null(Weaver.Inspect(dll));
    }

    // ------------------------------------------------------------------
    // Tier-2 reference weave: asset / node / component GUID-slot properties
    // ------------------------------------------------------------------

    private const string RefMoverFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefMover";

    [Fact]
    public void Tier2_weave_rewrites_reference_fields_to_blob_properties()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefMoverFqn);

        // Each reference field was removed and replaced by a same-named property.
        foreach (var fieldName in new[] { "AssetField", "NodeField", "CameraField" })
        {
            Assert.DoesNotContain(type.Fields, f => f.Name == fieldName);
            var property = Assert.Single(type.Properties, p => p.Name == fieldName);
            Assert.NotNull(property.GetMethod);
            Assert.NotNull(property.SetMethod);
        }

        // Each accessor routes through the matching typed reference helper — asset
        // through AssetRef, node through World.TryGetNode, component through TryGet —
        // and never through the value-field Unsafe.Read/WriteUnaligned path.
        var asset = type.Properties.Single(p => p.Name == "AssetField");
        Assert.Equal(1, CountCalls(asset.GetMethod.Body.Instructions, "ReadAssetRefField"));
        Assert.Equal(1, CountCalls(asset.SetMethod.Body.Instructions, "WriteAssetRefField"));

        var node = type.Properties.Single(p => p.Name == "NodeField");
        Assert.Equal(1, CountCalls(node.GetMethod.Body.Instructions, "ReadNodeRefField"));
        Assert.Equal(1, CountCalls(node.SetMethod.Body.Instructions, "WriteNodeRefField"));

        var camera = type.Properties.Single(p => p.Name == "CameraField");
        Assert.Equal(1, CountCalls(camera.GetMethod.Body.Instructions, "ReadComponentRefField"));
        Assert.Equal(1, CountCalls(camera.SetMethod.Body.Instructions, "WriteComponentRefField"));

        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));

        // The constructor's reference field-initializer store was discarded like any
        // woven field: the blob is authoritative and not attached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);

        // The per-type woven table records name:offset:size:tag for all three, in
        // offset order, with the 16-byte GUID-slot size and the ref tags (17/18).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal(
            "AssetField:0:16:17;NodeField:16:16:18;CameraField:32:16:18",
            (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier2_woven_reference_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier2FixtureAssembly(withLdflda: false);
        var woven = BuildTier2FixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The synthesized reference accessors (typed helper calls, upcast component
        // arguments, generic asset instantiation) must be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier2_weave_errors_loudly_on_ldflda_of_reference_field()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(RefMoverFqn + ".NodeField", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    // ------------------------------------------------------------------
    // Tier-3 dynamic string weave: variable-size, native-storage-backed
    // properties driven by a version-stamped read cache
    // ------------------------------------------------------------------

    private const string GreeterFqn = "Acacia.Weaver.TestFixtures.SynthesizedGreeter";

    [Fact]
    public void Tier3_weave_rewrites_string_field_to_cached_native_property()
    {
        var dll = BuildTier3StringFixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(GreeterFqn);

        // The string field is gone; a same-named readable/writable property took it.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Message");
        var property = Assert.Single(type.Properties, p => p.Name == "Message");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        // The weaver added exactly one private read-cache field, of the engine's
        // ScriptStringFieldCache type, to back the property.
        var cacheField = Assert.Single(
            type.Fields, f => f.FieldType.FullName == "Acacia.Engine.ScriptStringFieldCache");
        Assert.False(cacheField.IsPublic, "the read cache is a private implementation field");

        // The accessors route through the string helpers (not the blob span or the
        // Unsafe.Read/Write value path), threading the cache field by reference.
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadStringField"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteStringField"));
        Assert.Equal(0, CountCalls(property.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));
        Assert.Equal(0, CountCalls(property.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Contains(
            property.GetMethod.Body.Instructions,
            i => i.OpCode == OpCodes.Ldflda && i.Operand == cacheField);
        Assert.Contains(
            property.SetMethod.Body.Instructions,
            i => i.OpCode == OpCodes.Ldflda && i.Operand == cacheField);

        // The constructor's string initializer store was discarded like any woven
        // field: native DynamicScriptFields is authoritative and is not attached
        // during construction, so a woven string has no managed default.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(0, CountCalls(ctor.Body.Instructions, "set_Message"));

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "get_Message"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "set_Message"));

        // A dynamic string has no fixed blob width, so its woven-table record is
        // name:0:0:13 (offset 0, size 0, dynamic-string tag 13).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Message:0:0:13", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier3_woven_string_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier3StringFixtureAssembly(withLdflda: false);
        var woven = BuildTier3StringFixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The synthesized string accessors (a managed-ref ldflda to the cache field
        // threaded into the helper calls) must be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier3_weave_errors_loudly_on_ldflda_of_string_field()
    {
        var dll = BuildTier3StringFixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(GreeterFqn + ".Message", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    // ------------------------------------------------------------------
    // Tier-4 dynamic array weave: element loads/stores and length reads
    // rewritten in place to native array accessors (no managed array)
    // ------------------------------------------------------------------

    private const string ArrayScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedArrayScript";

    [Fact]
    public void Tier4_weave_rewrites_value_array_field_to_native_forwarders()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);

        // The array field is gone and, unlike a scalar/reference/string field, no
        // same-named property replaced it: element access is fused in place to
        // per-field forwarders instead.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Numbers");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Numbers");

        // The four forwarders the fused call sites target.
        var getter = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArrayGet");
        var setter = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArraySet");
        var length = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArrayLen");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArraySetAll");

        // Each forwarder routes through the matching AcaciaScript array helper -- the
        // fixed-width value-element helpers, not the string-element helpers.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "ReadArrayElementValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "WriteArrayElementValue"));
        Assert.Equal(1, CountCalls(length.Body.Instructions, "ReadArrayLength"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteArrayValue"));
        Assert.Equal(0, CountCalls(getter.Body.Instructions, "ReadArrayElementString"));

        // The read/write/length sites in Tick were fused to forwarder calls: no
        // managed array materialization (ldfld) and no ldelem/stelem/ldlen survive.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, i =>
            i.OpCode == OpCodes.Ldelem_I4 || i.OpCode == OpCodes.Stelem_I4 || i.OpCode == OpCodes.Ldlen);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArrayGet"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArraySet"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArrayLen"));

        // A whole-array assignment in a non-constructor method (`Numbers = new int[n]`)
        // becomes a SetAll forwarder call, not a stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Numbers>k__ArraySetAll"));

        // The constructor's field-initializer store was discarded: native storage is
        // authoritative and unattached during construction, so the array has no
        // managed default.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // A dynamic array has no fixed blob slot, so its woven-table record is
        // name:0:0:19 (offset 0, size 0, dynamic-array tag 19).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Numbers:0:0:19", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier4_weave_rewrites_string_array_field_through_string_helpers()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);

        Assert.DoesNotContain(type.Fields, f => f.Name == "Names");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Names");

        var getter = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArrayGet");
        var setter = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArraySet");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArraySetAll");

        // String elements are variable-width, so the forwarders route through the
        // string element helpers (two-call get, length-prefixed set/whole-array set),
        // never the fixed-width value helpers.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "ReadArrayElementString"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "WriteArrayElementString"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteArrayStringValue"));
        Assert.Equal(0, CountCalls(getter.Body.Instructions, "ReadArrayElementValue"));

        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Names:0:0:19", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier4_woven_array_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var stringElement in new[] { false, true })
        {
            var unwoven = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: stringElement);
            var woven = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: stringElement);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));

            // The fused element accessors (forwarder calls threading the field name and
            // element tag into the generic/string helpers) and the ctor's discarded
            // initializer must be fully verifiable IL, on both element shapes.
            Assert.Empty(RunIlVerify(ilverify, unwoven));
            Assert.Empty(RunIlVerify(ilverify, woven));
        }
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_ldelema_of_array_element()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: true, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldelema", ex.Message);
        Assert.Contains(ArrayScriptFqn + ".Numbers", ex.Message);

        // A loud error must not leave a half-woven assembly behind.
        Assert.Null(Weaver.Inspect(dll));
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// single-dimension array field (an <c>int[]</c> with tag-1 value elements, or a
    /// <c>string[]</c> with tag-13 string elements), a constructor initializer, a
    /// read/write/length site, and a whole-array reassignment, plus the baked manifest
    /// naming it under <c>dynamicFields</c> as a dynamic array (kind 1). With
    /// <paramref name="withLdelema"/> a method takes an element by address -- the
    /// element read-modify-writeback shape this stage rejects loudly.
    private static string BuildTier4ArrayFixtureAssembly(bool withLdelema, bool stringElement)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedArrayScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        TypeReference elementType = stringElement ? module.TypeSystem.String : module.TypeSystem.Int32;
        byte elementTag = stringElement ? (byte)13 : (byte)1;
        string fieldName = stringElement ? "Names" : "Numbers";
        var arrayType = new ArrayType(elementType);
        OpCode ldelem = stringElement ? OpCodes.Ldelem_Ref : OpCodes.Ldelem_I4;
        OpCode stelem = stringElement ? OpCodes.Stelem_Ref : OpCodes.Stelem_I4;

        var field = new FieldDefinition(fieldName, FieldAttributes.Public, arrayType);
        script.Fields.Add(field);

        // Constructor with an array field initializer (`public T[] Field = new T[3];`)
        // in the store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldc_I4_3);
        ctorIl.Emit(OpCodes.Newarr, elementType);
        ctorIl.Emit(OpCodes.Stfld, field);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Read one element, write one element, read the length.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        // element read: `_ = Field[0];`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldc_I4_0);
        tickIl.Emit(ldelem);
        tickIl.Emit(OpCodes.Pop);
        // element write: `Field[1] = <value>;`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldc_I4_1);
        if (stringElement)
        {
            tickIl.Emit(OpCodes.Ldstr, "x");
        }
        else
        {
            tickIl.Emit(OpCodes.Ldc_I4_7);
        }
        tickIl.Emit(stelem);
        // length read: `_ = Field.Length;`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldlen);
        tickIl.Emit(OpCodes.Conv_I4);
        tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Whole-array reassignment in a non-constructor: `Field = new T[2];`.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        replaceIl.Emit(OpCodes.Ldarg_0);
        replaceIl.Emit(OpCodes.Ldc_I4_2);
        replaceIl.Emit(OpCodes.Newarr, elementType);
        replaceIl.Emit(OpCodes.Stfld, field);
        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        if (withLdelema)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldfld, field);
            grabIl.Emit(OpCodes.Ldc_I4_0);
            grabIl.Emit(OpCodes.Ldelema, elementType);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            script.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it: an array is a
        // dynamic array (kind 1) carrying its element tag under dynamicFields, with no
        // fixed blob field of its own.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + ArrayScriptFqn + "\",\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"" + fieldName + "\",\"kind\":1,\"elementTag\":" + elementTag +
                ",\"keyTag\":0,\"valueTag\":0}]}]}",
        };
        manifest.Fields.Add(json);

        assembly.Write(dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// serialized <c>System.String</c> field (tag 13, dynamic scalar) with a
    /// constructor initializer and a read+write site, plus the baked manifest naming
    /// it under <c>dynamicFields</c>. With <paramref name="withLdflda"/> a method
    /// takes the string field by address — the read-modify-writeback shape this
    /// stage rejects loudly.
    private static string BuildTier3StringFixtureAssembly(bool withLdflda)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier3-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var greeter = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedGreeter",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(greeter);

        var message = new FieldDefinition("Message", FieldAttributes.Public, module.TypeSystem.String);
        greeter.Fields.Add(message);

        // Constructor with a string field initializer (`public string Message = "hi";`)
        // in the store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldstr, "hi");
        ctorIl.Emit(OpCodes.Stfld, message);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        greeter.Methods.Add(ctor);

        // A read+write site: `Message = Message;`.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, message);
        tickIl.Emit(OpCodes.Stfld, message);
        tickIl.Emit(OpCodes.Ret);
        greeter.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, message);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            greeter.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it: a string is a
        // dynamic scalar (kind 0) with value tag 13 under dynamicFields, carrying no
        // fixed blob field of its own.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + GreeterFqn + "\",\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"Message\",\"kind\":0,\"elementTag\":0,\"keyTag\":0," +
                "\"valueTag\":13}]}]}",
        };
        manifest.Fields.Add(json);

        assembly.Write(dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-field categories — an <c>AssetRef&lt;NodeAsset&gt;</c> (tag 17), a
    /// <c>Node</c> (tag 18), and a <c>Camera3D</c> component (tag 18) — a constructor
    /// initializer, and a read+write site per field, plus the baked manifest naming
    /// them. With <paramref name="withLdflda"/> a method takes the node ref by address.
    private static string BuildTier2FixtureAssembly(bool withLdflda)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier2-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var mover = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefMover",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(mover);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        var assetField = new FieldDefinition("AssetField", FieldAttributes.Public, assetRefInstance);
        var nodeField = new FieldDefinition("NodeField", FieldAttributes.Public, nodeType);
        var cameraField = new FieldDefinition("CameraField", FieldAttributes.Public, cameraType);
        mover.Fields.Add(assetField);
        mover.Fields.Add(nodeField);
        mover.Fields.Add(cameraField);

        // Constructor with a reference field initializer (`NodeField = null;`) in the
        // store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldnull);
        ctorIl.Emit(OpCodes.Stfld, nodeField);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        mover.Methods.Add(ctor);

        // A read+write site per field: `X = X;` for the two reference types, and an
        // AssetRef local round-trip that reads then writes the asset field.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, assetField);
        tickIl.Emit(OpCodes.Stfld, assetField);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, nodeField);
        tickIl.Emit(OpCodes.Stfld, nodeField);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, cameraField);
        tickIl.Emit(OpCodes.Stfld, cameraField);
        tickIl.Emit(OpCodes.Ret);
        mover.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, nodeField);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            mover.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it: each reference
        // is a 16-byte GUID slot (align 1) with the asset (17) or world (18) tag.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + RefMoverFqn + "\",\"fixedFields\":[" +
                "{\"name\":\"AssetField\",\"size\":16,\"align\":1,\"typeTag\":17}," +
                "{\"name\":\"NodeField\",\"size\":16,\"align\":1,\"typeTag\":18}," +
                "{\"name\":\"CameraField\",\"size\":16,\"align\":1,\"typeTag\":18}]}]}",
        };
        manifest.Fields.Add(json);

        assembly.Write(dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize the post-generator game-assembly shape described above. With
    /// <paramref name="withLdflda"/> an extra method takes the woven field by
    /// address — the read-modify-writeback shape this stage must reject loudly.
    private static string BuildTier1FixtureAssembly(bool withLdflda)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier1-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var mover = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedMover",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(mover);

        var speed = new FieldDefinition("Speed", FieldAttributes.Public, module.TypeSystem.Single);
        mover.Fields.Add(speed);

        // Constructor with a field initializer, in the store-before-base-call
        // order the C# compiler emits: `public float Speed = 10f;`.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldc_R4, 10f);
        ctorIl.Emit(OpCodes.Stfld, speed);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        mover.Methods.Add(ctor);

        // A read+write site: `Speed = Speed + 1f;`.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, speed);
        tickIl.Emit(OpCodes.Ldc_R4, 1f);
        tickIl.Emit(OpCodes.Add);
        tickIl.Emit(OpCodes.Stfld, speed);
        tickIl.Emit(OpCodes.Ret);
        mover.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, speed);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            mover.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it (float:
        // size 4, align 4, type tag 0).
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + MoverFqn + "\"," +
                "\"fixedFields\":[{\"name\":\"Speed\",\"size\":4,\"align\":4,\"typeTag\":0}]}]}",
        };
        manifest.Fields.Add(json);

        assembly.Write(dll);

        // Mirror a real game output layout: the engine sits next to the game
        // assembly, so ILVerify's assembly-directory reference glob resolves it.
        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4 — List<T> field is rewritten onto the live AcaciaScriptList<T>
    // view (member redirect, foreach retype, interface/LINQ escape, whole-list
    // assignment → set-all, loud diagnostics for the unweavable shapes)
    // ------------------------------------------------------------------

    private const string ListScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedListScript";

    private enum ListFixtureFlaw
    {
        None,
        UnsupportedMember,
        ConcreteSink,
        Ldflda,
    }

    /// A call/newobj whose receiver-or-return type is the concrete BCL
    /// <c>List&lt;T&gt;</c> or its struct enumerator — none may survive the weave.
    private static bool CallTargetsList(Instruction instruction) =>
        (instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt ||
         instruction.OpCode == OpCodes.Newobj) &&
        instruction.Operand is MethodReference reference &&
        reference.DeclaringType?.Resolve()?.FullName is
            "System.Collections.Generic.List`1" or "System.Collections.Generic.List`1/Enumerator";

    [Fact]
    public void Tier4_weave_rewrites_value_list_field_to_live_view()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);

        // The list field is gone and, like an array, no same-named property replaced
        // it: access is redirected onto the live view in place.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Values");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Values");

        // The per-field shim getter + set-all forwarder + instance shim cache.
        var getter = Assert.Single(type.Methods, m => m.Name == "<Values>k__ListShim");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Values>k__ListSetAll");
        Assert.Single(type.Fields, f => f.Name == "<Values>k__ListShimCache");

        // The getter lazily binds the view via CreateListShim; the set-all forwarder
        // routes a whole-list assignment through the fixed-width value helper.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteWholeListValue"));
        Assert.Equal(0, CountCalls(setAll.Body.Instructions, "WriteWholeListStrings"));

        // Tick's seven member sites: every ldfld became a shim-getter call, every
        // List<T> member call was redirected to the identically-named view member, and
        // no managed list materialization or List<T> call survives.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);
        Assert.Equal(7, CountCalls(tick.Body.Instructions, "<Values>k__ListShim"));
        foreach (var member in new[]
                     { "Add", "get_Count", "get_Item", "set_Item", "Contains", "Clear", "ToArray" })
        {
            Assert.Equal(1, CountCalls(tick.Body.Instructions, member));
        }

        // foreach: the GetEnumerator call is redirected, the struct-enumerator local is
        // retyped to the view's enumerator, and no List<T>(/Enumerator) call remains.
        var loop = type.Methods.Single(m => m.Name == "Loop");
        Assert.DoesNotContain(loop.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(loop.Body.Instructions, CallTargetsList);
        Assert.Equal(1, CountCalls(loop.Body.Instructions, "<Values>k__ListShim"));
        Assert.Contains(loop.Body.Variables, v =>
            v.VariableType.Resolve()?.FullName == "Acacia.Engine.AcaciaScriptList`1/Enumerator");

        // A whole-list assignment (`Values = new List<int>()`) and a null assignment
        // both become set-all forwarder calls, not stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Values>k__ListSetAll"));
        var setNull = type.Methods.Single(m => m.Name == "SetNull");
        Assert.DoesNotContain(setNull.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(setNull.Body.Instructions, "<Values>k__ListSetAll"));

        // Used through an IEnumerable<T> sink the list stays a live view: the ldfld
        // became a shim getter and the sink call was left untouched (no copy).
        var escape = type.Methods.Single(m => m.Name == "Escape");
        Assert.DoesNotContain(escape.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.Equal(1, CountCalls(escape.Body.Instructions, "<Values>k__ListShim"));
        Assert.Equal(1, CountCalls(escape.Body.Instructions, "Consume"));

        // The constructor's field-initializer store was dropped: native storage is
        // authoritative and unattached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // A dynamic list has no fixed blob slot, so its woven-table record is
        // name:0:0:20 (offset 0, size 0, dynamic-list tag 20).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Values:0:0:20", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier4_weave_rewrites_string_list_field_through_string_helpers()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);

        Assert.DoesNotContain(type.Fields, f => f.Name == "Names");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Names");

        // A string list is variable-width, so the set-all forwarder routes through the
        // string whole-list helper, never the fixed-width value helper.
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Names>k__ListSetAll");
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteWholeListStrings"));
        Assert.Equal(0, CountCalls(setAll.Body.Instructions, "WriteWholeListValue"));

        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);

        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Names:0:0:20", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier4_woven_list_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var stringElement in new[] { false, true })
        {
            var unwoven = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement);
            var woven = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));

            // The redirected member calls, the retyped foreach enumerator (struct local,
            // constrained. dispose), the set-all forwarders, and the dropped ctor
            // initializer must be fully verifiable IL, on both element shapes.
            Assert.Empty(RunIlVerify(ilverify, unwoven));
            Assert.Empty(RunIlVerify(ilverify, woven));
        }
    }

    [Fact]
    public void Tier4_list_weave_is_idempotent()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        // A second weave sees the marker and short-circuits: the field-weave pass does
        // not run again (no double rewrite of the already-woven live-view sites).
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_unsupported_list_member()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.UnsupportedMember, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("Reverse", ex.Message);
        Assert.Contains("no live-view equivalent", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_concrete_list_sink()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.ConcreteSink, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("stored into a concrete List<T> slot", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_ldflda_of_list_field()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.Ldflda, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// <c>List&lt;T&gt;</c> field (a <c>List&lt;int&gt;</c> with tag-1 value elements, or
    /// a <c>List&lt;string&gt;</c> with tag-13 string elements), a constructor
    /// initializer, a spread of member sites (Add/Count/indexer/Contains/Clear/ToArray),
    /// a <c>foreach</c>, an <c>IEnumerable&lt;T&gt;</c> hand-off, and whole-list/null
    /// reassignments, plus the baked manifest naming it under <c>dynamicFields</c> as a
    /// dynamic list (kind 2). A non-<see cref="ListFixtureFlaw.None"/> flaw adds one
    /// unweavable site (an unsupported member, a concrete-<c>List&lt;T&gt;</c> sink, or
    /// an <c>ldflda</c>) the weave must reject loudly.
    private static string BuildTier4ListFixtureAssembly(ListFixtureFlaw flaw, bool stringElement)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-list-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedListScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        byte elementTag = stringElement ? (byte)13 : (byte)1;
        string fieldName = stringElement ? "Names" : "Values";

        // Import the concrete BCL List<T> surface via reflection so the fixture carries
        // real member signatures (the shape Roslyn emits), not hand-built refs.
        Type listClrType = stringElement ? typeof(List<string>) : typeof(List<int>);
        Type enumClrType = stringElement ? typeof(List<string>.Enumerator) : typeof(List<int>.Enumerator);
        Type enumerableClrType = stringElement ? typeof(IEnumerable<string>) : typeof(IEnumerable<int>);

        var listType = module.ImportReference(listClrType);
        var listCtor = module.ImportReference(listClrType.GetConstructor(Type.EmptyTypes));
        var addM = module.ImportReference(listClrType.GetMethod("Add"));
        var getCount = module.ImportReference(listClrType.GetMethod("get_Count"));
        var getItem = module.ImportReference(listClrType.GetMethod("get_Item"));
        var setItem = module.ImportReference(listClrType.GetMethod("set_Item"));
        var containsM = module.ImportReference(listClrType.GetMethod("Contains"));
        var clearM = module.ImportReference(listClrType.GetMethod("Clear"));
        var toArrayM = module.ImportReference(listClrType.GetMethod("ToArray"));
        var getEnumerator = module.ImportReference(listClrType.GetMethod("GetEnumerator", Type.EmptyTypes));
        var enumTypeRef = module.ImportReference(enumClrType);
        var enumGetCurrent = module.ImportReference(enumClrType.GetMethod("get_Current"));
        var enumMoveNext = module.ImportReference(enumClrType.GetMethod("MoveNext"));
        var disposeM = module.ImportReference(typeof(IDisposable).GetMethod("Dispose"));
        var enumerableTypeRef = module.ImportReference(enumerableClrType);

        var field = new FieldDefinition(fieldName, FieldAttributes.Public, listType);
        script.Fields.Add(field);

        void EmitValue(ILProcessor il)
        {
            if (stringElement)
            {
                il.Emit(OpCodes.Ldstr, "x");
            }
            else
            {
                il.Emit(OpCodes.Ldc_I4_7);
            }
        }

        // Constructor with a `Field = new List<T>();` initializer in the store-before-
        // base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Newobj, listCtor);
        ctorIl.Emit(OpCodes.Stfld, field);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Add, Count, indexer get, indexer set, Contains, Clear, ToArray.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var t = tick.Body.GetILProcessor();
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); EmitValue(t); t.Emit(OpCodes.Callvirt, addM);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Callvirt, getCount); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Ldc_I4_0);
        t.Emit(OpCodes.Callvirt, getItem); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Ldc_I4_1); EmitValue(t);
        t.Emit(OpCodes.Callvirt, setItem);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); EmitValue(t);
        t.Emit(OpCodes.Callvirt, containsM); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Callvirt, clearM);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Callvirt, toArrayM); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Whole-list reassignment in a non-constructor: `Field = new List<T>();`.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var r = replace.Body.GetILProcessor();
        r.Emit(OpCodes.Ldarg_0); r.Emit(OpCodes.Newobj, listCtor); r.Emit(OpCodes.Stfld, field); r.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        // Null assignment: `Field = null;`.
        var setNull = new MethodDefinition("SetNull", MethodAttributes.Public, module.TypeSystem.Void);
        var s = setNull.Body.GetILProcessor();
        s.Emit(OpCodes.Ldarg_0); s.Emit(OpCodes.Ldnull); s.Emit(OpCodes.Stfld, field); s.Emit(OpCodes.Ret);
        script.Methods.Add(setNull);

        // A static sink taking IEnumerable<T> (the LINQ/interface hand-off shape).
        var consume = new MethodDefinition(
            "Consume",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        consume.Parameters.Add(new ParameterDefinition("items", ParameterAttributes.None, enumerableTypeRef));
        consume.Body.GetILProcessor().Emit(OpCodes.Ret);
        script.Methods.Add(consume);

        var escape = new MethodDefinition("Escape", MethodAttributes.Public, module.TypeSystem.Void);
        var e = escape.Body.GetILProcessor();
        e.Emit(OpCodes.Ldarg_0); e.Emit(OpCodes.Ldfld, field); e.Emit(OpCodes.Call, consume); e.Emit(OpCodes.Ret);
        script.Methods.Add(escape);

        // foreach (var x in Field) { } exactly as Roslyn lowers it: struct enumerator
        // in a local, MoveNext/Current via ldloca, try/finally with a constrained.
        // IDisposable.Dispose.
        var loop = new MethodDefinition("Loop", MethodAttributes.Public, module.TypeSystem.Void);
        loop.Body.InitLocals = true;
        var enumLocal = new VariableDefinition(enumTypeRef);
        loop.Body.Variables.Add(enumLocal);
        var l = loop.Body.GetILProcessor();

        var bodyStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var current = Instruction.Create(OpCodes.Call, enumGetCurrent);
        var popCurrent = Instruction.Create(OpCodes.Pop);
        var checkStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var moveNext = Instruction.Create(OpCodes.Call, enumMoveNext);
        var afterRet = Instruction.Create(OpCodes.Ret);
        var brToCheck = Instruction.Create(OpCodes.Br_S, checkStart);
        var brtrueBody = Instruction.Create(OpCodes.Brtrue_S, bodyStart);
        var leaveAfter = Instruction.Create(OpCodes.Leave_S, afterRet);
        var finStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var constrained = Instruction.Create(OpCodes.Constrained, enumTypeRef);
        var dispose = Instruction.Create(OpCodes.Callvirt, disposeM);
        var endFinally = Instruction.Create(OpCodes.Endfinally);

        l.Emit(OpCodes.Ldarg_0);
        l.Emit(OpCodes.Ldfld, field);
        l.Emit(OpCodes.Callvirt, getEnumerator);
        l.Emit(OpCodes.Stloc, enumLocal);
        l.Append(brToCheck);
        l.Append(bodyStart);
        l.Append(current);
        l.Append(popCurrent);
        l.Append(checkStart);
        l.Append(moveNext);
        l.Append(brtrueBody);
        l.Append(leaveAfter);
        l.Append(finStart);
        l.Append(constrained);
        l.Append(dispose);
        l.Append(endFinally);
        l.Append(afterRet);
        loop.Body.ExceptionHandlers.Add(new ExceptionHandler(ExceptionHandlerType.Finally)
        {
            TryStart = brToCheck,
            TryEnd = finStart,
            HandlerStart = finStart,
            HandlerEnd = afterRet,
        });
        script.Methods.Add(loop);

        switch (flaw)
        {
            case ListFixtureFlaw.UnsupportedMember:
            {
                // `Field.Reverse();` — an in-place List<T> member the live view has no
                // equivalent for.
                var reverse = module.ImportReference(listClrType.GetMethod("Reverse", Type.EmptyTypes));
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field); b.Emit(OpCodes.Callvirt, reverse);
                b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.ConcreteSink:
            {
                // `List<T> leaked = this.Field;` — a hand-off to a concrete List<T> slot.
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                bad.Body.InitLocals = true;
                bad.Body.Variables.Add(new VariableDefinition(listType));
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field); b.Emit(OpCodes.Stloc_0); b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }

            case ListFixtureFlaw.Ldflda:
            {
                // The list field taken by managed address.
                var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                var b = bad.Body.GetILProcessor();
                b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldflda, field); b.Emit(OpCodes.Pop); b.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
                break;
            }
        }

        // The baked manifest exactly as the source generator emits it: a list is a
        // dynamic list (kind 2) carrying its element tag under dynamicFields, with no
        // fixed blob field of its own.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + ListScriptFqn + "\",\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"" + fieldName + "\",\"kind\":2,\"elementTag\":" + elementTag +
                ",\"keyTag\":0,\"valueTag\":0}]}]}",
        };
        manifest.Fields.Add(json);

        assembly.Write(dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4 — reference-element collections. An array or List<T> whose element
    // is an AssetRef<T> (tag 17), a Node, or a Component (tag 18) is stored as a
    // 16-byte GUID element and weaves through the reference helpers/factories,
    // exactly like a fixed reference field resolves per access.
    // ------------------------------------------------------------------

    private const string RefArrayScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefArrayScript";
    private const string RefListScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefListScript";

    [Fact]
    public void Tier4_weave_rewrites_ref_array_fields_through_ref_helpers()
    {
        var dll = BuildTier4RefArrayFixtureAssembly();
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefArrayScriptFqn);

        // Each reference-element array field is gone, replaced in place by per-field
        // element forwarders (no same-named property, exactly like a value array).
        foreach (var f in new[] { "Assets", "Nodes", "Cameras" })
        {
            Assert.DoesNotContain(type.Fields, fld => fld.Name == f);
            Assert.DoesNotContain(type.Properties, p => p.Name == f);
        }

        // AssetRef elements route through the asset helpers; Node elements through the
        // node helpers; Component elements through the component helpers -- never the
        // fixed-width value helpers.
        var assetGet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArrayGet");
        var assetSet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArraySet");
        var assetSetAll = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArraySetAll");
        Assert.Equal(1, CountCalls(assetGet.Body.Instructions, "ReadArrayElementAssetRef"));
        Assert.Equal(1, CountCalls(assetSet.Body.Instructions, "WriteArrayElementAssetRef"));
        Assert.Equal(1, CountCalls(assetSetAll.Body.Instructions, "WriteArrayAssetRefValue"));
        Assert.Equal(0, CountCalls(assetGet.Body.Instructions, "ReadArrayElementValue"));

        var nodeGet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArrayGet");
        var nodeSet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArraySet");
        var nodeSetAll = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArraySetAll");
        Assert.Equal(1, CountCalls(nodeGet.Body.Instructions, "ReadArrayElementNode"));
        Assert.Equal(1, CountCalls(nodeSet.Body.Instructions, "WriteArrayElementNodeRef"));
        Assert.Equal(1, CountCalls(nodeSetAll.Body.Instructions, "WriteArrayNodeRefValue"));

        var cameraGet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArrayGet");
        var cameraSet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArraySet");
        var cameraSetAll = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArraySetAll");
        Assert.Equal(1, CountCalls(cameraGet.Body.Instructions, "ReadArrayElementComponent"));
        Assert.Equal(1, CountCalls(cameraSet.Body.Instructions, "WriteArrayElementComponentRef"));
        Assert.Equal(1, CountCalls(cameraSetAll.Body.Instructions, "WriteArrayComponentRefValue"));

        // Element accesses in Tick were fused: no managed array materialization survives.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, i =>
            i.OpCode == OpCodes.Ldelem_Any || i.OpCode == OpCodes.Ldelem_Ref ||
            i.OpCode == OpCodes.Stelem_Any || i.OpCode == OpCodes.Stelem_Ref || i.OpCode == OpCodes.Ldlen);

        // The whole-array reassignments became SetAll forwarder calls, not stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Assets>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Nodes>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Cameras>k__ArraySetAll"));

        // The ctor's field-initializer stores were dropped: native storage is authoritative.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // Each dynamic array carries a name:0:0:19 woven-table record.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        var record = (string)attribute.ConstructorArguments[0].Value;
        Assert.Contains("Assets:0:0:19", record);
        Assert.Contains("Nodes:0:0:19", record);
        Assert.Contains("Cameras:0:0:19", record);
    }

    [Fact]
    public void Tier4_woven_ref_array_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier4RefArrayFixtureAssembly();
        var woven = BuildTier4RefArrayFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The fused reference-element accessors (generic asset/node/component helper
        // calls threading the field name) and the dropped ctor initializers must all
        // be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier4_ref_array_weave_is_idempotent()
    {
        var dll = BuildTier4RefArrayFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    [Fact]
    public void Tier4_weave_rewrites_ref_list_fields_through_ref_factories()
    {
        var dll = BuildTier4RefListFixtureAssembly();
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefListScriptFqn);

        foreach (var f in new[] { "Assets", "Nodes", "Cameras" })
        {
            Assert.DoesNotContain(type.Fields, fld => fld.Name == f);
            Assert.DoesNotContain(type.Properties, p => p.Name == f);
        }

        // The getter for each field binds the matching reference factory (which bakes
        // the tag and the resolve/extract marshaling); the set-all forwarder routes the
        // whole-list assignment through the matching reference writer.
        var assetGet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ListShim");
        var assetSetAll = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ListSetAll");
        Assert.Equal(1, CountCalls(assetGet.Body.Instructions, "CreateAssetRefListShim"));
        Assert.Equal(0, CountCalls(assetGet.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(assetSetAll.Body.Instructions, "WriteWholeListAssetRefs"));

        var nodeGet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ListShim");
        var nodeSetAll = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ListSetAll");
        Assert.Equal(1, CountCalls(nodeGet.Body.Instructions, "CreateNodeRefListShim"));
        Assert.Equal(1, CountCalls(nodeSetAll.Body.Instructions, "WriteWholeListNodeRefs"));

        var cameraGet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ListShim");
        var cameraSetAll = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ListSetAll");
        Assert.Equal(1, CountCalls(cameraGet.Body.Instructions, "CreateComponentRefListShim"));
        Assert.Equal(1, CountCalls(cameraSetAll.Body.Instructions, "WriteWholeListComponentRefs"));

        // No managed List<T> materialization survives in Tick.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);

        // Each dynamic list carries a name:0:0:20 woven-table record.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        var record = (string)attribute.ConstructorArguments[0].Value;
        Assert.Contains("Assets:0:0:20", record);
        Assert.Contains("Nodes:0:0:20", record);
        Assert.Contains("Cameras:0:0:20", record);
    }

    [Fact]
    public void Tier4_woven_ref_list_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier4RefListFixtureAssembly();
        var woven = BuildTier4RefListFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier4_ref_list_weave_is_idempotent()
    {
        var dll = BuildTier4RefListFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    /// Rebind a member reference (imported from an open generic definition) onto a
    /// closed <see cref="GenericInstanceType"/> host, so its <c>T</c>-typed signature
    /// resolves at the element type -- the shape Roslyn emits for a
    /// <c>List&lt;EngineType&gt;</c> member call.
    private static MethodReference MakeHostInstanceGeneric(MethodReference self, GenericInstanceType instance)
    {
        var reference = new MethodReference(self.Name, self.ReturnType, instance)
        {
            HasThis = self.HasThis,
            ExplicitThis = self.ExplicitThis,
            CallingConvention = self.CallingConvention,
        };
        foreach (var parameter in self.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }

        foreach (var generic in self.GenericParameters)
        {
            reference.GenericParameters.Add(new GenericParameter(generic.Name, reference));
        }

        return reference;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-element array categories -- <c>AssetRef&lt;NodeAsset&gt;[]</c> (tag 17),
    /// <c>Node[]</c> (tag 18), and <c>Camera3D[]</c> (tag 18) -- each with a constructor
    /// initializer, an element read + element write + length read in Tick, and a
    /// whole-array reassignment in Replace, plus the baked manifest naming them under
    /// dynamicFields as dynamic arrays (kind 1).
    private static string BuildTier4RefArrayFixtureAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-refarray-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefArrayScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        var assetsField = new FieldDefinition("Assets", FieldAttributes.Public, new ArrayType(assetRefInstance));
        var nodesField = new FieldDefinition("Nodes", FieldAttributes.Public, new ArrayType(nodeType));
        var camerasField = new FieldDefinition("Cameras", FieldAttributes.Public, new ArrayType(cameraType));
        script.Fields.Add(assetsField);
        script.Fields.Add(nodesField);
        script.Fields.Add(camerasField);

        // Constructor: `Assets = new AssetRef<NodeAsset>[3]; Nodes = new Node[3];
        // Cameras = new Camera3D[3];` in the store-before-base-call order Roslyn emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, assetRefInstance); ctorIl.Emit(OpCodes.Stfld, assetsField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, nodeType); ctorIl.Emit(OpCodes.Stfld, nodesField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, cameraType); ctorIl.Emit(OpCodes.Stfld, camerasField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Tick: one element read + one element write + one length read per field. The
        // AssetRef element is a struct (ldelem.any/stelem.any of a default local); the
        // Node/Component elements are references (ldelem.ref/stelem.ref of null).
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        tick.Body.InitLocals = true;
        var assetLocal = new VariableDefinition(assetRefInstance);
        tick.Body.Variables.Add(assetLocal);
        var tickIl = tick.Body.GetILProcessor();

        // AssetRef element: read `_ = Assets[0];`, write `Assets[1] = default;`, `_ = Assets.Length;`.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Any, assetRefInstance); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldc_I4_1);
        tickIl.Emit(OpCodes.Ldloca_S, assetLocal); tickIl.Emit(OpCodes.Initobj, assetRefInstance); tickIl.Emit(OpCodes.Ldloc, assetLocal);
        tickIl.Emit(OpCodes.Stelem_Any, assetRefInstance);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);

        // Node element: read/write/length.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Ref); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldc_I4_1); tickIl.Emit(OpCodes.Ldnull); tickIl.Emit(OpCodes.Stelem_Ref);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);

        // Component element: read/write/length.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Ref); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldc_I4_1); tickIl.Emit(OpCodes.Ldnull); tickIl.Emit(OpCodes.Stelem_Ref);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Replace: whole-array reassignment per field.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, assetRefInstance); replaceIl.Emit(OpCodes.Stfld, assetsField);
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, nodeType); replaceIl.Emit(OpCodes.Stfld, nodesField);
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, cameraType); replaceIl.Emit(OpCodes.Stfld, camerasField);
        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + RefArrayScriptFqn + "\",\"fixedFields\":[]," +
                "\"dynamicFields\":[" +
                "{\"name\":\"Assets\",\"kind\":1,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0}," +
                "{\"name\":\"Nodes\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0}," +
                "{\"name\":\"Cameras\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0}]}]}",
        };
        manifest.Fields.Add(json);

        assembly.Write(dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-element list categories -- <c>List&lt;AssetRef&lt;NodeAsset&gt;&gt;</c>
    /// (tag 17), <c>List&lt;Node&gt;</c> (tag 18), and <c>List&lt;Camera3D&gt;</c>
    /// (tag 18) -- each with a constructor initializer, an Add + indexer-read in Tick,
    /// and a whole-list reassignment in Replace, plus the baked manifest naming them
    /// under dynamicFields as dynamic lists (kind 2).
    private static string BuildTier4RefListFixtureAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-reflist-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefListScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        // The open BCL List<T> definition, imported once; its members are rebound onto
        // each closed element instance so their T-typed signatures resolve.
        var listOpenDef = module.ImportReference(typeof(List<>)).Resolve();
        var listCtorOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));
        var listAddOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.Name == "Add" && m.Parameters.Count == 1));
        var listGetItemOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.Name == "get_Item" && m.Parameters.Count == 1));

        (FieldDefinition Field, GenericInstanceType ListType, TypeReference Element, bool IsStruct) MakeField(
            string fieldName, TypeReference element, bool isStruct)
        {
            var listType = new GenericInstanceType(module.ImportReference(listOpenDef));
            listType.GenericArguments.Add(element);
            var field = new FieldDefinition(fieldName, FieldAttributes.Public, listType);
            script.Fields.Add(field);
            return (field, listType, element, isStruct);
        }

        var assets = MakeField("Assets", assetRefInstance, isStruct: true);
        var nodes = MakeField("Nodes", nodeType, isStruct: false);
        var cameras = MakeField("Cameras", cameraType, isStruct: false);
        var all = new[] { assets, nodes, cameras };

        // Constructor: `Field = new List<T>();` per field, store-before-base-call.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        foreach (var f in all)
        {
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(listCtorOpen, f.ListType));
            ctorIl.Emit(OpCodes.Stfld, f.Field);
        }

        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Tick: `Field.Add(<elem>); _ = Field[0];` per field. A struct element pushes a
        // default local; a reference element pushes null.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        tick.Body.InitLocals = true;
        var assetLocal = new VariableDefinition(assetRefInstance);
        tick.Body.Variables.Add(assetLocal);
        var tickIl = tick.Body.GetILProcessor();
        foreach (var f in all)
        {
            tickIl.Emit(OpCodes.Ldarg_0);
            tickIl.Emit(OpCodes.Ldfld, f.Field);
            if (f.IsStruct)
            {
                tickIl.Emit(OpCodes.Ldloca_S, assetLocal);
                tickIl.Emit(OpCodes.Initobj, assetRefInstance);
                tickIl.Emit(OpCodes.Ldloc, assetLocal);
            }
            else
            {
                tickIl.Emit(OpCodes.Ldnull);
            }

            tickIl.Emit(OpCodes.Callvirt, MakeHostInstanceGeneric(listAddOpen, f.ListType));

            tickIl.Emit(OpCodes.Ldarg_0);
            tickIl.Emit(OpCodes.Ldfld, f.Field);
            tickIl.Emit(OpCodes.Ldc_I4_0);
            tickIl.Emit(OpCodes.Callvirt, MakeHostInstanceGeneric(listGetItemOpen, f.ListType));
            tickIl.Emit(OpCodes.Pop);
        }

        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Replace: whole-list reassignment per field (`Field = new List<T>();`).
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        foreach (var f in all)
        {
            replaceIl.Emit(OpCodes.Ldarg_0);
            replaceIl.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(listCtorOpen, f.ListType));
            replaceIl.Emit(OpCodes.Stfld, f.Field);
        }

        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":1,\"types\":[{\"fullName\":\"" + RefListScriptFqn + "\",\"fixedFields\":[]," +
                "\"dynamicFields\":[" +
                "{\"name\":\"Assets\",\"kind\":2,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0}," +
                "{\"name\":\"Nodes\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0}," +
                "{\"name\":\"Cameras\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0}]}]}",
        };
        manifest.Fields.Add(json);

        assembly.Write(dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    private static List<string> NonEmptyLines(string path) =>
        File.ReadAllLines(path).Where(l => l.Trim().Length > 0).ToList();

    private static int CountCalls(IEnumerable<Instruction> body, string methodName) =>
        body.Count(i =>
            (i.OpCode == OpCodes.Call || i.OpCode == OpCodes.Callvirt) &&
            i.Operand is MethodReference reference && reference.Name == methodName);

    private static bool HasLdcI8(IEnumerable<Instruction> body, long value) =>
        body.Any(i => i.OpCode == OpCodes.Ldc_I8 && i.Operand is long operand && operand == value);

    private static bool HasLdcI4(IEnumerable<Instruction> body, int value) =>
        body.Any(i => i.OpCode == OpCodes.Ldc_I4 && i.Operand is int operand && operand == value);
}
