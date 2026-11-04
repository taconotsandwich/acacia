// Acacia IL weaver command-line entry point.
//
// Rewrites one compiled game assembly so the native ECS blob becomes the
// authoritative field store. This skeleton injects the [AcaciaWeaved] marker
// (idempotent) and preserves the portable PDB; later stages add field-access
// rewriting passes behind the same driver.
//
// Compile-time weave (an assembly the source generator already processed):
//   Acacia.Weaver --assembly <path> [--references-file <path>] [--reference <path>]...
//   Acacia.Weaver --inspect --assembly <path>
//
// Import weave of a single prebuilt game library (adds the synthesized facade):
//   Acacia.Weaver --import --assembly <path> [--references-file <path>]
//
// Batch import weave of referenced prebuilt game libraries (the MSBuild path):
//   Acacia.Weaver --import-references --candidates-file <path> --cache-dir <dir>
//                 --originals-out <path> --wovens-out <path> [--references-file <path>]
//
// List an assembly's public types for the API docs, leaving the assembly as it is:
//   Acacia.Weaver --api-inventory --assembly <path> --output <path>
//
// The build must fail loudly rather than ship an unwoven assembly, so any
// failure prints a single-line diagnostic to stderr and exits non-zero.

using Acacia.Weaver;

return WeaverCli.Run(args);

static class WeaverCli
{
    public static int Run(string[] args)
    {
        var assemblyPaths = new List<string>();
        string? referencesFile = null;
        string? candidatesFile = null;
        string? cacheDir = null;
        string? originalsOut = null;
        string? wovensOut = null;
        string? metadataOut = null;
        string? rustOutputDir = null;
        string? binaryOutputDir = null;
        string? output = null;
        var references = new List<string>();
        var inspect = false;
        var import = false;
        var importReferences = false;
        var metadata = false;
        var apiInventory = false;

        for (var i = 0; i < args.Length; i++)
        {
            switch (args[i])
            {
                case "--assembly":
                    if (!TryTakeValue(args, ref i, out var assemblyPath))
                    {
                        return Fail("--assembly requires a path argument");
                    }
                    assemblyPaths.Add(assemblyPath);
                    break;
                case "--references-file":
                    if (!TryTakeValue(args, ref i, out referencesFile))
                    {
                        return Fail("--references-file requires a path argument");
                    }
                    break;
                case "--reference":
                    if (!TryTakeValue(args, ref i, out var reference))
                    {
                        return Fail("--reference requires a path argument");
                    }
                    references.Add(reference);
                    break;
                case "--candidates-file":
                    if (!TryTakeValue(args, ref i, out candidatesFile))
                    {
                        return Fail("--candidates-file requires a path argument");
                    }
                    break;
                case "--cache-dir":
                    if (!TryTakeValue(args, ref i, out cacheDir))
                    {
                        return Fail("--cache-dir requires a path argument");
                    }
                    break;
                case "--originals-out":
                    if (!TryTakeValue(args, ref i, out originalsOut))
                    {
                        return Fail("--originals-out requires a path argument");
                    }
                    break;
                case "--wovens-out":
                    if (!TryTakeValue(args, ref i, out wovensOut))
                    {
                        return Fail("--wovens-out requires a path argument");
                    }
                    break;
                case "--metadata-out":
                    if (!TryTakeValue(args, ref i, out metadataOut))
                    {
                        return Fail("--metadata-out requires a path argument");
                    }
                    break;
                case "--rust-output-dir":
                    if (!TryTakeValue(args, ref i, out rustOutputDir))
                    {
                        return Fail("--rust-output-dir requires a path argument");
                    }
                    break;
                case "--binary-output-dir":
                    if (!TryTakeValue(args, ref i, out binaryOutputDir))
                    {
                        return Fail("--binary-output-dir requires a path argument");
                    }
                    break;
                case "--output":
                    if (!TryTakeValue(args, ref i, out output))
                    {
                        return Fail("--output requires a path argument");
                    }
                    break;
                case "--api-inventory":
                    apiInventory = true;
                    break;
                case "--inspect":
                    inspect = true;
                    break;
                case "--import":
                    import = true;
                    break;
                case "--import-references":
                    importReferences = true;
                    break;
                case "--metadata":
                    metadata = true;
                    break;
                default:
                    return Fail($"unknown argument: {args[i]}");
            }
        }

        if (output is not null && !apiInventory)
        {
            return Fail("--output requires --api-inventory");
        }

        try
        {
            if (apiInventory)
            {
                if (metadata || inspect || import || importReferences || referencesFile is not null ||
                    references.Count != 0 || assemblyPaths.Count != 1 || output is null)
                {
                    return Fail("usage: Acacia.Weaver --api-inventory --assembly <path> --output <path>");
                }
                ApiInventory.Write(assemblyPaths[0], output);
                return 0;
            }

            if (metadata)
            {
                if (inspect || import || importReferences || referencesFile is not null ||
                    references.Count != 0 || candidatesFile is not null || cacheDir is not null ||
                    originalsOut is not null || wovensOut is not null || metadataOut is not null)
                {
                    return Fail("--metadata cannot be combined with weave, inspect, import, or reference options");
                }
                return RunMetadata(assemblyPaths, rustOutputDir, binaryOutputDir);
            }

            if (referencesFile is not null)
            {
                references.AddRange(ReadReferencesFile(referencesFile));
            }

            if (importReferences)
            {
                return RunImportBatch(
                    candidatesFile,
                    cacheDir,
                    originalsOut,
                    wovensOut,
                    metadataOut,
                    references);
            }

            if (assemblyPaths.Count != 1)
            {
                return Fail(
                    "usage: Acacia.Weaver --assembly <path> " +
                    "[--references-file <path>] [--reference <path>]... [--inspect] [--import]");
            }
            string assemblyPath = assemblyPaths[0];

            if (inspect)
            {
                var version = Weaver.Inspect(assemblyPath);
                Console.WriteLine(version is int woven
                    ? $"weaved: version {woven} ({assemblyPath})"
                    : $"not weaved ({assemblyPath})");
                return 0;
            }

            var result = Weaver.Run(new WeaveOptions(assemblyPath, references, import));
            switch (result.Outcome)
            {
                case WeaveOutcome.AlreadyWoven:
                    Console.WriteLine(
                        $"acacia-weaver: already weaved (version {result.Version}), skipping {assemblyPath}");
                    break;
                default:
                    Console.WriteLine(
                        $"acacia-weaver: weaved {assemblyPath} " +
                        $"(version {result.Version}, passes: {string.Join(", ", result.AppliedPasses)})");
                    break;
            }

            foreach (var diagnostic in result.Diagnostics)
            {
                Console.WriteLine(diagnostic);
            }

            return 0;
        }
        catch (WeaverException ex)
        {
            return Fail(ex.Message);
        }
        catch (Exception ex)
        {
            // Anything else is unexpected; surface the type so the build log is
            // actionable rather than a bare message.
            return Fail($"{ex.GetType().Name}: {ex.Message}");
        }
    }

    private static int RunMetadata(
        IReadOnlyList<string> assemblyPaths,
        string? rustOutputDir,
        string? binaryOutputDir)
    {
        if (assemblyPaths.Count == 0 || string.IsNullOrWhiteSpace(rustOutputDir) ||
            string.IsNullOrWhiteSpace(binaryOutputDir))
        {
            return Fail(
                "usage: Acacia.Weaver --metadata --assembly <woven-path> " +
                "[--assembly <woven-path>]... --rust-output-dir <dir> " +
                "--binary-output-dir <dir>");
        }
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Compile(assemblyPaths);
        ShippedMetadataCompiler.Write(artifacts, rustOutputDir, binaryOutputDir);
        Console.WriteLine(
            $"acacia-weaver: emitted shipped metadata for {assemblyPaths.Count} woven assembly(s)");
        return 0;
    }

    private static int RunImportBatch(
        string? candidatesFile, string? cacheDir, string? originalsOut, string? wovensOut,
        string? metadataOut,
        List<string> references)
    {
        if (string.IsNullOrEmpty(candidatesFile) || string.IsNullOrEmpty(cacheDir) ||
            string.IsNullOrEmpty(originalsOut) || string.IsNullOrEmpty(wovensOut) ||
            string.IsNullOrEmpty(metadataOut))
        {
            return Fail(
                "usage: Acacia.Weaver --import-references --candidates-file <path> --cache-dir <dir> " +
                "--originals-out <path> --wovens-out <path> --metadata-out <path> " +
                "[--references-file <path>]");
        }

        var candidates = ImportBatch.ReadListFile(candidatesFile);
        ImportBatch.Run(new ImportBatchOptions(
            candidates,
            references,
            cacheDir,
            originalsOut,
            wovensOut,
            metadataOut));
        return 0;
    }

    private static IEnumerable<string> ReadReferencesFile(string path)
    {
        if (!File.Exists(path))
        {
            throw new WeaverException($"references file not found: {path}");
        }

        foreach (var line in File.ReadAllLines(path))
        {
            var trimmed = line.Trim();
            if (trimmed.Length > 0)
            {
                yield return trimmed;
            }
        }
    }

    private static bool TryTakeValue(string[] args, ref int index, out string value)
    {
        if (index + 1 >= args.Length)
        {
            value = string.Empty;
            return false;
        }

        index++;
        value = args[index];
        return true;
    }

    private static int Fail(string message)
    {
        Console.Error.WriteLine($"acacia-weaver: {message}");
        return 1;
    }
}
