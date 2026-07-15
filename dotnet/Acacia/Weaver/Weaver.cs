using System.Collections.Generic;
using System.IO;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Acacia.Weaver.Passes;

namespace Acacia.Weaver;

/// <summary>
/// The Acacia IL weaver driver: reads a game assembly, runs the pass list, and
/// writes the rewritten assembly (and its PDB) back in place.
/// </summary>
public static class Weaver
{
    /// <summary>
    /// Weaver format version. Bump when a pass changes the on-disk IL contract so
    /// an engine that loads a stale-woven assembly can detect the mismatch via the
    /// <see cref="MarkerPass.MarkerFullName"/> marker.
    /// </summary>
    public const int Version = 11;

    /// <summary>
    /// The ordered pass list for a compile-time weave of an assembly the source
    /// generator already processed. The field-weave pass rewrites Tier-1
    /// serialized fields into ECS-blob-backed properties before the marker is
    /// stamped; the marker stays last so it doubles as the idempotency signal for
    /// a fully-woven assembly.
    /// </summary>
    private static IReadOnlyList<IWeaverPass> Passes { get; } = new IWeaverPass[]
    {
        new Tier1FieldWeavePass(),
        new LifecycleDescriptorPass(),
        new MarkerPass(),
    };

    /// <summary>
    /// The ordered pass list for an import weave (see <see cref="WeaveOptions.Import"/>):
    /// a prebuilt game library the source generator never touched. The facade
    /// pass runs first so it synthesizes the registration surface before the
    /// marker is stamped.
    /// </summary>
    private static IReadOnlyList<IWeaverPass> ImportPasses { get; } = new IWeaverPass[]
    {
        new ImportFacadePass(),
        new LifecycleDescriptorPass(),
        new MarkerPass(),
    };

    /// <summary>
    /// Weave <paramref name="options"/>'s assembly in place.
    /// </summary>
    /// <remarks>
    /// Read strategy: the assembly is copied fully into memory
    /// (<see cref="ReaderParameters.InMemory"/>) so no file handle is held open,
    /// which lets the rewritten module be written straight back to the same path
    /// on both Windows and macOS without a temp-file dance. Symbols are read with
    /// a non-throwing provider so an assembly built without a PDB still weaves.
    /// The write preserves the module MVID (Cecil does not regenerate it) and,
    /// when symbols were present, the portable PDB with its sequence points, so
    /// the debugger keeps working through the weave.
    /// </remarks>
    public static WeaveResult Run(WeaveOptions options)
    {
        var assemblyPath = Path.GetFullPath(options.AssemblyPath);
        if (!File.Exists(assemblyPath))
        {
            throw new WeaverException($"assembly to weave was not found: {assemblyPath}");
        }

        var targetDirectory = Path.GetDirectoryName(assemblyPath) ?? ".";
        using var resolver = new WeaverAssemblyResolver(targetDirectory, options.ReferencePaths);

        var readerParameters = new ReaderParameters
        {
            ReadingMode = ReadingMode.Immediate,
            InMemory = true,
            AssemblyResolver = resolver,
            ReadSymbols = true,
            // Do not fail the build merely because a PDB is absent; weave without
            // symbols in that case.
            SymbolReaderProvider = new DefaultSymbolReaderProvider(throwIfNoSymbol: false),
        };

        using var assembly = AssemblyDefinition.ReadAssembly(assemblyPath, readerParameters);
        var module = assembly.MainModule;

        // Idempotency guard: an already-woven assembly is left untouched. This is
        // the fast path taken when an incremental MSBuild build re-runs the weave
        // target over an unchanged intermediate assembly.
        if (MarkerPass.TryGetVersion(assembly, out var existingVersion))
        {
            if (existingVersion != Version)
            {
                throw new WeaverException(
                    $"target assembly '{module.Assembly.Name.Name}' carries " +
                    $"{MarkerPass.MarkerFullName} version {existingVersion}, but this weaver requires " +
                    $"version {Version}. Rebuild from an unweaved original so the current weaver can " +
                    "validate and rewrite the complete assembly.");
            }

            return new WeaveResult(
                WeaveOutcome.AlreadyWoven, existingVersion,
                System.Array.Empty<string>(), System.Array.Empty<string>());
        }

        var context = new WeaveContext(module, Version);
        IReadOnlyList<IWeaverPass> passes = options.Import &&
            !(ImportFacadePass.ContainsFacade(module) &&
              ImportFacadePass.HasGeneratedEcsManifest(module))
            ? ImportPasses
            : Passes;
        var applied = new List<string>();
        var changed = false;
        foreach (var pass in passes)
        {
            if (pass.Apply(context))
            {
                changed = true;
                applied.Add(pass.Name);
            }
        }

        if (changed)
        {
            var writerParameters = new WriterParameters
            {
                WriteSymbols = module.HasSymbols,
            };
            module.Write(assemblyPath, writerParameters);
        }

        return new WeaveResult(
            WeaveOutcome.Woven, Version, applied, new List<string>(context.Diagnostics));
    }

    /// <summary>
    /// Read the marker version of an assembly without modifying it.
    /// </summary>
    /// <returns>The marker version, or <c>null</c> if the assembly is not woven.</returns>
    public static int? Inspect(string assemblyPath)
    {
        var fullPath = Path.GetFullPath(assemblyPath);
        if (!File.Exists(fullPath))
        {
            throw new WeaverException($"assembly to inspect was not found: {fullPath}");
        }

        var readerParameters = new ReaderParameters
        {
            ReadingMode = ReadingMode.Deferred,
            InMemory = true,
        };
        using var assembly = AssemblyDefinition.ReadAssembly(fullPath, readerParameters);
        return MarkerPass.TryGetVersion(assembly, out var version) ? version : null;
    }
}
