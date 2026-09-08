using System.Text.Json;

if (args is ["--self-test"])
{
    ContractTests.Run();
    return;
}
if (args.Length != 2) throw new ArgumentException("Expected contract-input.json and report.json.");
JsonSerializerOptions json = new() { PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower, WriteIndented = true };
ContractInput input = JsonSerializer.Deserialize<ContractInput>(File.ReadAllText(args[0]), json)
    ?? throw new ArgumentException("Empty package contract input.");
ContractReport report = ContractCheck.Run(input);
File.WriteAllText(args[1], JsonSerializer.Serialize(report, json));
Console.WriteLine($"Managed package contract: {report.Sources} sources, {report.Contexts} conditional contexts, "
    + $"{report.References} references, {report.Findings.Count} violations.");
foreach (Finding finding in report.Findings.Take(30))
    Console.Error.WriteLine($"{finding.Path}({finding.Line}): {finding.Kind}: {finding.Reference}; "
        + $"packages=[{string.Join(',', finding.Packages)}]; defines=[{string.Join(',', finding.Defines)}]");
if (report.Findings.Count != 0) Environment.ExitCode = 1;

internal sealed record PackageInput(string Id, string Define, bool Required, string[] Requires);
internal sealed record SourceInput(string Path, string[][] Requirements, bool EditorOnly = false);
internal sealed record GeneratedInput(string Name, string[][] Requirements);
internal sealed record ContractInput(PackageInput[] Packages, SourceInput[] Sources, GeneratedInput[]? GeneratedTypes = null);
internal sealed record Finding(string Kind, string Path, int Line, string Reference, string[] Packages, string[] Defines);
internal sealed record ContractReport(bool Finished, int Sources, int Contexts, int References, List<Finding> Findings);
