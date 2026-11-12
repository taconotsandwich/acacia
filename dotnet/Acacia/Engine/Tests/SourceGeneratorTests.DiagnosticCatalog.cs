using System.Reflection;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void DiagnosticDescriptors_ExactlyMatchAnalyzerReleaseCatalog()
    {
        Assembly assembly = typeof(BehaviourRegistrationGenerator).Assembly;
        IReadOnlyList<DiagnosticDescriptor> descriptors = CollectDescriptors(assembly);
        IReadOnlyList<ReleaseRule> rules = LoadReleaseRules(assembly);

        string[] errors = CompareDescriptorCatalog(descriptors, rules);

        Assert.True(
            errors.Length == 0,
            $"source-generator diagnostic catalog drift:{Environment.NewLine}{string.Join(Environment.NewLine, errors)}");
    }

    [Fact]
    public void DiagnosticCatalogComparisonRejectsMissingDuplicateAndMismatchedRules()
    {
        DiagnosticDescriptor descriptor = new(
            "ACACIA_TEST_001",
            "test",
            "test",
            "Acacia.Test",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true);
        ReleaseRule correct = new("ACACIA_TEST_001", "Acacia.Test", "Error");

        Assert.Equal(
            ["descriptor ACACIA_TEST_001 is absent from the analyzer release catalog"],
            CompareDescriptorCatalog([descriptor], []));
        Assert.Equal(
            ["analyzer release catalog contains duplicate rule ACACIA_TEST_001"],
            CompareDescriptorCatalog([descriptor], [correct, correct]));
        Assert.Equal(
            ["ACACIA_TEST_001 severity differs: descriptor Error, catalog Warning"],
            CompareDescriptorCatalog(
                [descriptor],
                [correct with { Severity = "Warning" }]));
        Assert.Equal(
            ["ACACIA_TEST_001 category differs: descriptor Acacia.Test, catalog Other"],
            CompareDescriptorCatalog(
                [descriptor],
                [correct with { Category = "Other" }]));
        Assert.Equal(
            ["descriptor contains duplicate rule ACACIA_TEST_001"],
            CompareDescriptorCatalog([descriptor, descriptor], [correct]));

        ReleaseRule shared = new("ACAPERSIST001", "Acacia.Persistence", "Error");
        DiagnosticDescriptor persistence = new(
            "ACAPERSIST001", "persistence", "persistence", "Acacia.Persistence", DiagnosticSeverity.Error, isEnabledByDefault: true);
        DiagnosticDescriptor dataAsset = new(
            "ACAPERSIST001", "data asset", "data asset", "Acacia.Persistence", DiagnosticSeverity.Warning, isEnabledByDefault: true);
        Assert.Empty(CompareDescriptorCatalog([persistence, persistence], [shared]));
        Assert.Equal(
            ["ACAPERSIST001 severity differs: descriptor Warning, catalog Error"],
            CompareDescriptorCatalog([persistence, dataAsset], [shared]));
    }

    private static IReadOnlyList<DiagnosticDescriptor> CollectDescriptors(Assembly assembly)
    {
        var descriptors = new List<DiagnosticDescriptor>();
        foreach (Type type in assembly.GetTypes().OrderBy(type => type.FullName, StringComparer.Ordinal))
        {
            IEnumerable<FieldInfo> fields = type.GetFields(
                BindingFlags.Public
                | BindingFlags.NonPublic
                | BindingFlags.Static
                | BindingFlags.DeclaredOnly);
            foreach (FieldInfo field in fields.OrderBy(field => field.Name, StringComparer.Ordinal))
            {
                if (field.FieldType != typeof(DiagnosticDescriptor))
                {
                    continue;
                }
                descriptors.Add(
                    Assert.IsType<DiagnosticDescriptor>(
                        field.GetValue(null)));
            }
        }
        Assert.NotEmpty(descriptors);
        return descriptors;
    }

    private static IReadOnlyList<ReleaseRule> LoadReleaseRules(Assembly assembly)
    {
        var active = new Dictionary<string, ReleaseRule>(StringComparer.Ordinal);
        foreach (string suffix in
                 new[]
                 {
                     "AnalyzerReleases.Shipped.md",
                     "AnalyzerReleases.Unshipped.md",
                 })
        {
            string resourceName = Assert.Single(
                assembly.GetManifestResourceNames(),
                name => name.EndsWith(suffix, StringComparison.Ordinal));
            using Stream stream = Assert.IsAssignableFrom<Stream>(
                assembly.GetManifestResourceStream(resourceName));
            using var reader = new StreamReader(stream);
            ApplyReleaseFile(reader.ReadToEnd(), active);
        }
        Assert.NotEmpty(active);
        return active.Values.OrderBy(rule => rule.Id, StringComparer.Ordinal).ToArray();
    }

    private static void ApplyReleaseFile(
        string source,
        IDictionary<string, ReleaseRule> active)
    {
        ReleaseSection section = ReleaseSection.None;
        foreach (string rawLine in source.Split('\n'))
        {
            string line = rawLine.Trim();
            if (line.StartsWith("### ", StringComparison.Ordinal))
            {
                section = line switch
                {
                    "### New Rules" => ReleaseSection.Active,
                    "### Changed Rules" => ReleaseSection.Active,
                    "### Removed Rules" => ReleaseSection.Removed,
                    _ => ReleaseSection.None,
                };
                continue;
            }
            if (section == ReleaseSection.None || !TryParseRule(line, out ReleaseRule rule))
            {
                continue;
            }
            if (section == ReleaseSection.Removed)
            {
                active.Remove(rule.Id);
            }
            else if (!active.TryAdd(rule.Id, rule))
            {
                throw new InvalidOperationException(
                    $"analyzer release files declare active rule {rule.Id} more than once");
            }
        }
    }

    private static bool TryParseRule(string line, out ReleaseRule rule)
    {
        rule = null!;
        if (!line.Contains('|'))
        {
            return false;
        }
        string[] cells = line.Split('|').Select(cell => cell.Trim()).ToArray();
        if (cells.Length < 3
            || cells[0] == "Rule ID"
            || cells[0].Length == 0
            || cells[0].All(character => character == '-'))
        {
            return false;
        }
        rule = new ReleaseRule(cells[0], cells[1], cells[2]);
        return true;
    }

    private static string[] CompareDescriptorCatalog(
        IReadOnlyList<DiagnosticDescriptor> descriptors,
        IReadOnlyList<ReleaseRule> rules)
    {
        var errors = new List<string>();
        UniqueById(
            descriptors.Where(descriptor => !SharedDescriptorIds.Contains(descriptor.Id)),
            descriptor => descriptor.Id,
            "descriptor",
            errors);
        IReadOnlyDictionary<string, ReleaseRule> ruleById =
            UniqueById(
                rules,
                rule => rule.Id,
                "analyzer release catalog rule",
                errors);

        foreach (DiagnosticDescriptor descriptor in descriptors)
        {
            string id = descriptor.Id;
            if (!ruleById.TryGetValue(id, out ReleaseRule? rule))
            {
                errors.Add($"descriptor {id} is absent from the analyzer release catalog");
                continue;
            }
            if (!string.Equals(descriptor.Category, rule.Category, StringComparison.Ordinal))
            {
                errors.Add(
                    $"{id} category differs: descriptor {descriptor.Category}, catalog {rule.Category}");
            }
            string severity = descriptor.DefaultSeverity.ToString();
            if (!string.Equals(severity, rule.Severity, StringComparison.Ordinal))
            {
                errors.Add(
                    $"{id} severity differs: descriptor {severity}, catalog {rule.Severity}");
            }
        }
        foreach (string id in ruleById.Keys)
        {
            if (!descriptors.Any(descriptor => descriptor.Id == id))
            {
                errors.Add($"analyzer release catalog contains retired or unknown rule {id}");
            }
        }
        errors.Sort(StringComparer.Ordinal);
        return errors.ToArray();
    }

    /// <summary>
    /// Ids that two generators declare: a data asset's codec problems report under the
    /// persistence ids, from TreeCodecGenerator as well as PersistenceGenerator. Each
    /// declaration must still match the catalog row.
    /// </summary>
    private static readonly HashSet<string> SharedDescriptorIds = new(StringComparer.Ordinal)
    {
        "ACAPERSIST001",
        "ACAPERSIST002",
        "ACAPERSIST003",
    };

    private static IReadOnlyDictionary<string, T> UniqueById<T>(
        IEnumerable<T> values,
        Func<T, string> id,
        string label,
        ICollection<string> errors)
    {
        var result = new Dictionary<string, T>(StringComparer.Ordinal);
        foreach (T value in values)
        {
            string key = id(value);
            if (!result.TryAdd(key, value))
            {
                errors.Add($"{label.Replace(" rule", "", StringComparison.Ordinal)} contains duplicate rule {key}");
            }
        }
        return result;
    }

    private enum ReleaseSection
    {
        None,
        Active,
        Removed,
    }

    private sealed record ReleaseRule(string Id, string Category, string Severity);
}
