using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using Mono.Cecil;
using Acacia.Weaver.Passes;

namespace Acacia.Weaver;

/// <summary>
/// Inputs to a batch import weave (see <see cref="ImportBatch"/>).
/// </summary>
/// <param name="Candidates">
/// Prebuilt reference DLLs to consider (MSBuild <c>@(ReferencePath)</c> after a
/// coarse pre-filter). The batch itself applies the authoritative
/// qualification: references the engine, not the engine, has no facade yet,
/// contains <c>AcaciaScript</c> subclasses, and is not already woven.
/// </param>
/// <param name="ReferencePaths">
/// The full <c>@(ReferencePath)</c> set, seeding the Cecil resolver so the base
/// chain, callback interfaces, and attributes of each candidate resolve.
/// </param>
/// <param name="CacheDir">
/// Per-project intermediate cache directory (under <c>obj</c>). Each qualifying
/// original is woven into <c>{CacheDir}/{contentHash}/{fileName}</c>; the
/// original is never mutated.
/// </param>
/// <param name="OriginalsOut">Plan file listing the originals that were retargeted.</param>
/// <param name="WovensOut">Plan file listing the parallel woven copies.</param>
public sealed record ImportBatchOptions(
    IReadOnlyList<string> Candidates,
    IReadOnlyList<string> ReferencePaths,
    string CacheDir,
    string OriginalsOut,
    string WovensOut);

/// <summary>
/// Weaves every qualifying prebuilt game-library reference into a per-project
/// content-addressed cache and writes the retarget plan the MSBuild import
/// target consumes. Idempotent and incremental: an unchanged original hashes to
/// the same cache path, and a cache entry that already carries the weave marker
/// is reused without re-weaving.
/// </summary>
/// <remarks>
/// This is where a prebuilt reference is rewritten IL-in/IL-out. IL rewriting
/// invalidates a strong-name signature, so a signed vendor DLL loses its
/// signature in the woven copy; this is accepted (strong names are rare in game
/// packages). The original reference on disk is never mutated -- the weave
/// always targets the copy under <c>CacheDir</c>.
/// </remarks>
public static class ImportBatch
{
    public static void Run(ImportBatchOptions options)
    {
        Directory.CreateDirectory(options.CacheDir);

        var originals = new List<string>();
        var wovens = new List<string>();
        var diagnostics = new List<string>();

        foreach (string candidate in options.Candidates)
        {
            if (!File.Exists(candidate))
            {
                continue;
            }

            if (!Qualifies(candidate, options.ReferencePaths))
            {
                continue;
            }

            string hash = ContentHash(candidate);
            string wovenDir = Path.Combine(options.CacheDir, hash);
            string wovenPath = Path.Combine(wovenDir, Path.GetFileName(candidate));

            bool cacheHit = File.Exists(wovenPath) && Weaver.Inspect(wovenPath) is not null;
            if (!cacheHit)
            {
                Directory.CreateDirectory(wovenDir);
                File.Copy(candidate, wovenPath, overwrite: true);
                CopySiblingPdb(candidate, wovenPath);

                WeaveResult result = Weaver.Run(new WeaveOptions(wovenPath, options.ReferencePaths, Import: true));
                diagnostics.AddRange(result.Diagnostics);
                Console.WriteLine(
                    $"acacia-weaver: import-weaved '{Path.GetFileName(candidate)}' " +
                    $"(version {result.Version}, passes: {string.Join(", ", result.AppliedPasses)}) -> {wovenPath}");
            }
            else
            {
                Console.WriteLine(
                    $"acacia-weaver: import cache hit '{Path.GetFileName(candidate)}' -> {wovenPath}");
            }

            originals.Add(Path.GetFullPath(candidate));
            wovens.Add(Path.GetFullPath(wovenPath));
        }

        File.WriteAllLines(options.OriginalsOut, originals);
        File.WriteAllLines(options.WovensOut, wovens);

        // Canonical MSBuild warnings on stdout: the Exec task parses these and
        // raises them as real build warnings so the gaps are never silent.
        foreach (string diagnostic in diagnostics)
        {
            Console.WriteLine(diagnostic);
        }
    }

    /// <summary>
    /// The authoritative import-qualification test. A candidate qualifies only
    /// when it is a prebuilt game library the source generator never processed.
    /// </summary>
    private static bool Qualifies(string path, IReadOnlyList<string> references)
    {
        string directory = Path.GetDirectoryName(Path.GetFullPath(path)) ?? ".";
        using var resolver = new WeaverAssemblyResolver(directory, references);
        var readerParameters = new ReaderParameters
        {
            ReadingMode = ReadingMode.Deferred,
            InMemory = true,
            AssemblyResolver = resolver,
        };

        using AssemblyDefinition assembly = AssemblyDefinition.ReadAssembly(path, readerParameters);
        if (MarkerPass.IsWoven(assembly))
        {
            return false;
        }

        ModuleDefinition module = assembly.MainModule;
        if (ImportFacadePass.IsEngineAssembly(module))
        {
            return false;
        }
        if (!ImportFacadePass.ReferencesEngine(module))
        {
            return false;
        }
        if (ImportFacadePass.ContainsFacade(module))
        {
            return false;
        }
        return ImportFacadePass.EnumerateScripts(module).Count > 0;
    }

    private static string ContentHash(string path)
    {
        ulong hash = XxHash64.Hash(File.ReadAllBytes(path));
        return hash.ToString("x16");
    }

    private static void CopySiblingPdb(string original, string wovenPath)
    {
        string originalPdb = Path.ChangeExtension(original, ".pdb");
        if (File.Exists(originalPdb))
        {
            File.Copy(originalPdb, Path.ChangeExtension(wovenPath, ".pdb"), overwrite: true);
        }
    }

    /// <summary>Read a newline-delimited path list, skipping blank lines.</summary>
    public static IReadOnlyList<string> ReadListFile(string path)
    {
        if (!File.Exists(path))
        {
            throw new WeaverException($"list file not found: {path}");
        }

        var result = new List<string>();
        foreach (string line in File.ReadAllLines(path, Encoding.UTF8))
        {
            string trimmed = line.Trim();
            if (trimmed.Length > 0)
            {
                result.Add(trimmed);
            }
        }
        return result;
    }
}
