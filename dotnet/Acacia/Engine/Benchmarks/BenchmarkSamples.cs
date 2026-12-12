using System.Text;
using System.Text.Json;

internal sealed class BenchmarkFixture
{
    private readonly IReadOnlyDictionary<string, ulong> _seeds;

    internal BenchmarkFixture(IReadOnlyDictionary<string, ulong> seeds) => _seeds = seeds;

    internal ulong WorkloadSeed(string id) => _seeds.TryGetValue(id, out ulong seed)
        ? seed
        : throw new InvalidOperationException(
            $"Sample '{id}' was not required during benchmark setup.");

    internal string WorkloadTag(string id) => $"sample-{WorkloadSeed(id):x16}";
}

internal static class BenchmarkSamples
{
    private const string EnvironmentName = "ACACIA_BENCH_SAMPLES";
    private static readonly HashSet<string> KnownIds =
        new(StringComparer.Ordinal) { "sample-core", "sample-2d-minimal", "sample-3d-minimal" };

    internal static BenchmarkFixture Require(params string[] ids)
    {
        if (ids.Length == 0)
            throw new InvalidOperationException("At least one benchmark sample is required.");
        var requested = new HashSet<string>(StringComparer.Ordinal);
        foreach (string id in ids)
        {
            if (!KnownIds.Contains(id))
                throw new InvalidOperationException($"Unknown benchmark sample '{id}'.");
            if (!requested.Add(id))
                throw new InvalidOperationException(
                    $"Benchmark sample '{id}' was required more than once.");
        }

        string raw = Environment.GetEnvironmentVariable(EnvironmentName)
            ?? throw new InvalidOperationException(
                $"{EnvironmentName} is required for every benchmark process.");
        using JsonDocument document = JsonDocument.Parse(raw);
        if (document.RootElement.ValueKind != JsonValueKind.Object)
            throw new InvalidOperationException($"{EnvironmentName} must be a JSON object.");

        var values = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (JsonProperty property in document.RootElement.EnumerateObject())
        {
            if (!KnownIds.Contains(property.Name))
                throw new InvalidOperationException(
                    $"{EnvironmentName} contains unknown sample '{property.Name}'.");
            if (!values.TryAdd(
                    property.Name,
                    property.Value.GetString()
                        ?? throw new InvalidOperationException(
                            $"Sample '{property.Name}' path must be a string.")))
            {
                throw new InvalidOperationException(
                    $"{EnvironmentName} contains duplicate sample '{property.Name}'.");
            }
        }

        if (values.Count != requested.Count || !requested.SetEquals(values.Keys))
            throw new InvalidOperationException(
                $"{EnvironmentName} samples must exactly match this benchmark target.");

        var seeds = new Dictionary<string, ulong>(StringComparer.Ordinal);
        foreach (string id in ids)
        {
            SampleText sample = Validate(id, values[id]);
            ulong seed = Hash(0xcbf29ce484222325UL, id);
            seed = Hash(seed, sample.Manifest);
            seed = Hash(seed, sample.Registry);
            seed = Hash(seed, sample.StartupWorld);
            seeds.Add(id, seed);
        }
        return new BenchmarkFixture(seeds);
    }

    private static SampleText Validate(string id, string value)
    {
        if (!Path.IsPathFullyQualified(value))
            throw new InvalidOperationException($"Benchmark sample '{id}' path must be absolute.");

        string root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(value));
        if (!string.Equals(root, value, StringComparison.Ordinal))
            throw new InvalidOperationException(
                $"Benchmark sample '{id}' path must be canonical: {value}");
        if (!string.Equals(Path.GetFileName(root), id, StringComparison.Ordinal))
            throw new InvalidOperationException(
                $"Benchmark sample '{id}' does not match directory {root}.");

        string manifestPath = Path.Combine(root, "acacia.toml");
        string manifest = ReadNonempty(manifestPath, "project manifest");
        string registry = ReadActiveRegistry(root);
        string startup = ReadStartupWorld(manifest, manifestPath);
        if (Path.IsPathFullyQualified(startup))
            throw new InvalidOperationException("Startup world path must be project-relative.");

        string startupPath = Path.GetFullPath(Path.Combine(root, startup));
        string prefix = root + Path.DirectorySeparatorChar;
        if (!startupPath.StartsWith(prefix, StringComparison.Ordinal))
            throw new InvalidOperationException("Startup world escapes the sample root.");
        string startupWorld = ReadNonempty(startupPath, "startup world");
        RequireStartupWorldFormat(startupWorld, startupPath);
        return new SampleText(manifest, registry, startupWorld);
    }

    private static string ReadActiveRegistry(string root)
    {
        string headPath = Path.Combine(root, "imports", "assets.registry");
        string head = ReadNonempty(headPath, "project import HEAD");
        const string ImportStoreSchema = "0";
        const string prefix = "schema = " + ImportStoreSchema + "\ngeneration_sha256 = \"";
        const string suffix = "\"\n";
        if (!head.StartsWith(prefix, StringComparison.Ordinal)
            || !head.EndsWith(suffix, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Project import HEAD is not canonical: {headPath}");
        }

        string generation = head[prefix.Length..^suffix.Length];
        if (!IsCanonicalSha256(generation)
            || !string.Equals(
                head,
                $"{prefix}{generation}{suffix}",
                StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Project import HEAD has an invalid generation digest: {headPath}");
        }

        string registryPath = Path.Combine(
            root,
            "imports",
            "generations",
            generation,
            "registry.toml");
        return ReadNonempty(registryPath, "asset registry");
    }

    private static bool IsCanonicalSha256(string value)
    {
        if (value.Length != 64)
            return false;
        foreach (char character in value)
        {
            if (!char.IsAsciiDigit(character) && (character < 'a' || character > 'f'))
                return false;
        }
        return true;
    }

    private static ulong Hash(ulong seed, string value)
    {
        const ulong fnvPrime = 0x100000001b3UL;
        foreach (byte valueByte in Encoding.UTF8.GetBytes(value))
        {
            seed ^= valueByte;
            seed = unchecked(seed * fnvPrime);
        }
        return seed;
    }

    private static string ReadStartupWorld(string manifest, string path)
    {
        bool inBuild = false;
        foreach (string rawLine in manifest.Split('\n'))
        {
            string line = rawLine.Trim();
            if (line.Length > 0 && line[0] == '[')
            {
                inBuild = string.Equals(line, "[build]", StringComparison.Ordinal);
                continue;
            }
            if (!inBuild || !line.StartsWith("startup_world", StringComparison.Ordinal))
                continue;

            int equals = line.IndexOf('=');
            if (equals < 0)
                break;
            string value = line[(equals + 1)..].Trim();
            if (value.Length >= 2 && value[0] == '"' && value[^1] == '"')
                return value[1..^1];
            break;
        }
        throw new InvalidOperationException($"{path} has no valid build.startup_world.");
    }

    private static void RequireStartupWorldFormat(string world, string path)
    {
        const string NodeFileFormat = "0";
        bool inNodeFile = false;
        foreach (string rawLine in world.Split('\n'))
        {
            string line = rawLine.Trim();
            if (line.Length > 0 && line[0] == '[')
            {
                inNodeFile = string.Equals(line, "[node_file]", StringComparison.Ordinal);
                continue;
            }
            if (!inNodeFile || !line.StartsWith("format_version", StringComparison.Ordinal))
                continue;

            int equals = line.IndexOf('=');
            string value = equals >= 0 ? line[(equals + 1)..].Trim() : string.Empty;
            if (string.Equals(value, NodeFileFormat, StringComparison.Ordinal))
                return;
            throw new InvalidOperationException(
                $"Startup world {path} node file: unsupported version {value}; expected {NodeFileFormat}.");
        }
        throw new InvalidOperationException($"Startup world {path} node file: version is missing.");
    }

    private static string ReadNonempty(string path, string label)
    {
        string text = File.ReadAllText(path);
        if (string.IsNullOrWhiteSpace(text))
            throw new InvalidOperationException($"{label} is empty: {path}");
        return text;
    }

    private readonly record struct SampleText(
        string Manifest,
        string Registry,
        string StartupWorld);
}
