if (args is ["--self-test"])
{
    SurfaceTests.Run();
    return;
}
if (args.Length != 5)
    throw new ArgumentException("Expected assembly path and all-source, selected-source, define, and all-package-define list files.");

SurfaceInput input = new(args[0], args[0], File.ReadAllLines(args[1]), File.ReadAllLines(args[2]),
    SurfaceInput.ReadDefines(args[3]), SurfaceInput.ReadDefines(args[4]));
string[] fullDefines = input.Defines
    .Where(define => !define.StartsWith("ACACIA_ENGINE_PACKAGE_", StringComparison.Ordinal))
    .Concat(input.AllPackageDefines)
    .Append("ACACIA_ENGINE_PACKAGE_FILTERED")
    .Distinct(StringComparer.Ordinal)
    .ToArray();
SourceSurface universe = SourceSurface.Read(input.AllSources, fullDefines);
SourceSurface selected = SourceSurface.Read(input.SelectedSources, input.Defines);
AssemblySurface actual = AssemblySurface.Read(input.AssemblyPath);
List<string> failures = SurfaceComparison.Compare(universe, selected, actual);
if (failures.Count != 0)
{
    Console.Error.WriteLine($"{input.Label}: surface mismatch:\n{string.Join('\n', failures)}");
    Environment.ExitCode = 1;
    return;
}
Console.WriteLine($"{input.Label}: {selected.Types.Count} declared public types checked.");

internal sealed record SurfaceInput(
    string Label, string AssemblyPath, string[] AllSources, string[] SelectedSources,
    string[] Defines, string[] AllPackageDefines)
{
    public static string[] ReadDefines(string path) => File.ReadAllLines(path)
        .SelectMany(line => line.Split(';', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        .ToArray();
}

internal static class SurfaceComparison
{
    public static List<string> Compare(SourceSurface universe, SourceSurface selected, AssemblySurface actual)
    {
        List<string> failures = [];
        foreach (string type in universe.Types.Union(selected.Types))
        {
            if (selected.Types.Contains(type))
            {
                if (!actual.PublicTypes.Contains(type)) failures.Add($"Missing public type {type}");
            }
            else if (actual.Types.Contains(type)) failures.Add($"Excluded type remains in assembly: {type}");
        }
        foreach (string type in selected.Types)
        {
            HashSet<string> expected = selected.Members.GetValueOrDefault(type) ?? [];
            HashSet<string> known = universe.Members.GetValueOrDefault(type) ?? [];
            HashSet<string> publicMembers = actual.PublicMembers.GetValueOrDefault(type) ?? [];
            foreach (string member in expected.Except(publicMembers))
                failures.Add($"Missing public member {type}.{member}");
            HashSet<string> allMembers = actual.Members.GetValueOrDefault(type) ?? [];
            foreach (string member in known.Except(expected).Intersect(allMembers))
                failures.Add($"Excluded member remains in assembly: {type}.{member}");
        }
        return failures;
    }
}
