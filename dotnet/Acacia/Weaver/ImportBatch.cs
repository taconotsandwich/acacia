using System.Buffers.Binary;
using System;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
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
/// qualification: references the engine, is not the engine, contains game script
/// or data types, and either needs weaving or already carries exact-current shipped
/// metadata. An existing facade does not skip validation.
/// </param>
/// <param name="ReferencePaths">
/// The full <c>@(ReferencePath)</c> set, seeding the Cecil resolver so the base
/// chain, callback interfaces, and attributes of each candidate resolve.
/// </param>
/// <param name="CacheDir">
/// Per-project intermediate cache directory (under <c>obj</c>). Each qualifying
/// original is woven into
/// <c>{CacheDir}/v{Weaver.Version}-{contentHash}-{referenceHash}/{fileName}</c>;
/// the original is never mutated. Versioning the identity prevents an older
/// facade-only weave or one resolved against different dependencies from
/// masquerading as a current cache hit.
/// </param>
/// <param name="OriginalsOut">Plan file listing the originals that were retargeted.</param>
/// <param name="WovensOut">Plan file listing the parallel woven copies.</param>
/// <param name="MetadataOut">Plan file listing every exact-current metadata input.</param>
public sealed record ImportBatchOptions(
    IReadOnlyList<string> Candidates,
    IReadOnlyList<string> ReferencePaths,
    string CacheDir,
    string OriginalsOut,
    string WovensOut,
    string MetadataOut);

/// <summary>
/// Weaves every qualifying prebuilt game-library reference into a per-project
/// content-addressed cache and writes the retarget plan the MSBuild import
/// target consumes. Idempotent and incremental: an unchanged original hashes to
/// the same versioned cache path, and a cache entry carrying the exact current
/// weave marker is reused without re-weaving.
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
        string referenceInputsHash = ReferenceInputsHash(options.ReferencePaths);

        var originals = new List<string>();
        var wovens = new List<string>();
        var diagnostics = new List<string>();
        var metadata = new List<string>();

        foreach (string candidate in options.Candidates)
        {
            if (!File.Exists(candidate))
            {
                continue;
            }

            ImportCandidateKind kind = Classify(candidate, options.ReferencePaths);
            if (kind == ImportCandidateKind.Excluded)
            {
                continue;
            }
            if (kind == ImportCandidateKind.CurrentWoven)
            {
                _ = ShippedMetadataCompiler.Extract(candidate);
                metadata.Add(Path.GetFullPath(candidate));
                continue;
            }

            string cacheIdentity =
                $"v{Weaver.Version}-{ContentHash(candidate)}-{referenceInputsHash}";
            string wovenDir = Path.Combine(options.CacheDir, cacheIdentity);
            string wovenPath = Path.Combine(wovenDir, Path.GetFileName(candidate));

            bool cacheHit = IsValidCacheHit(candidate, wovenPath);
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
            metadata.Add(Path.GetFullPath(wovenPath));
        }

        File.WriteAllLines(options.OriginalsOut, originals);
        File.WriteAllLines(options.WovensOut, wovens);
        File.WriteAllLines(
            options.MetadataOut,
            metadata.Distinct(StringComparer.Ordinal).Order(StringComparer.Ordinal));

        // Canonical MSBuild warnings on stdout: the Exec task parses these and
        // raises them as real build warnings so the gaps are never silent.
        foreach (string diagnostic in diagnostics)
        {
            Console.WriteLine(diagnostic);
        }
    }

    /// <summary>
    /// The authoritative import-qualification test for generatorless imports,
    /// source-built references, and exact-current woven metadata inputs.
    /// </summary>
    private static ImportCandidateKind Classify(
        string path,
        IReadOnlyList<string> references)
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
        ModuleDefinition module = assembly.MainModule;
        if (ImportFacadePass.IsEngineAssembly(module))
        {
            return ImportCandidateKind.Excluded;
        }
        if (!ImportFacadePass.ReferencesEngine(module))
        {
            return ImportCandidateKind.Excluded;
        }
        bool containsDataAssets = ImportFacadePass.ContainsDataAssets(module);
        bool hasGeneratedEcsManifest = ImportFacadePass.HasGeneratedEcsManifest(module);
        ImportFacadePass.ThrowIfGeneratedDataFacadeMissing(module);
        if (containsDataAssets && !hasGeneratedEcsManifest)
        {
            ImportFacadePass.ThrowIfImportedDataAssets(module);
        }
        if (ImportFacadePass.EnumerateScripts(module).Count == 0 && !containsDataAssets)
        {
            return ImportCandidateKind.Excluded;
        }

        if (MarkerPass.TryGetVersion(assembly, out int markerVersion))
        {
            if (markerVersion == Weaver.Version)
            {
                return ImportCandidateKind.CurrentWoven;
            }

            throw new WeaverException(
                $"import candidate '{assembly.Name.Name}' carries " +
                $"{MarkerPass.MarkerFullName} version {markerVersion}, but this import weaver requires " +
                $"version {Weaver.Version}. Supply the original unweaved DLL so it can be fully " +
                "qualified and validated.");
        }
        return ImportCandidateKind.NeedsWeave;
    }

    private enum ImportCandidateKind
    {
        Excluded,
        NeedsWeave,
        CurrentWoven,
    }

    private static string ContentHash(string path)
    {
        return Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(path))).ToLowerInvariant();
    }

    private static string ReferenceInputsHash(IReadOnlyList<string> references)
    {
        string[] paths = references
            .Where(File.Exists)
            .Select(Path.GetFullPath)
            .Distinct(StringComparer.Ordinal)
            .Order(StringComparer.Ordinal)
            .ToArray();
        using IncrementalHash digest = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        foreach (string path in paths)
        {
            byte[] snapshot = File.ReadAllBytes(path);
            AppendDigestValue(digest, Encoding.UTF8.GetBytes(path));
            AppendDigestValue(digest, Encoding.UTF8.GetBytes(AssemblyIdentity(snapshot)));
            AppendDigestValue(digest, SHA256.HashData(snapshot));
        }
        return Convert.ToHexString(digest.GetHashAndReset()).ToLowerInvariant();
    }

    private static string AssemblyIdentity(byte[] snapshot)
    {
        try
        {
            using var stream = new MemoryStream(snapshot, writable: false);
            using AssemblyDefinition assembly = AssemblyDefinition.ReadAssembly(stream);
            return assembly.Name.FullName;
        }
        catch (BadImageFormatException)
        {
            return "<non-managed>";
        }
    }

    private static void AppendDigestValue(IncrementalHash digest, byte[] value)
    {
        Span<byte> length = stackalloc byte[sizeof(uint)];
        BinaryPrimitives.WriteUInt32LittleEndian(length, checked((uint)value.Length));
        digest.AppendData(length);
        digest.AppendData(value);
    }

    private static bool IsValidCacheHit(string originalPath, string wovenPath)
    {
        if (!File.Exists(wovenPath))
            return false;
        try
        {
            if (Weaver.Inspect(wovenPath) != Weaver.Version)
                return false;
            using AssemblyDefinition original = AssemblyDefinition.ReadAssembly(originalPath);
            using AssemblyDefinition woven = AssemblyDefinition.ReadAssembly(wovenPath);
            if (!string.Equals(
                    original.Name.FullName,
                    woven.Name.FullName,
                    StringComparison.Ordinal) ||
                original.MainModule.Mvid != woven.MainModule.Mvid)
            {
                return false;
            }
            _ = ShippedMetadataCompiler.Extract(wovenPath);
            return true;
        }
        catch (Exception error) when (error is IOException or BadImageFormatException or WeaverException)
        {
            return false;
        }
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
