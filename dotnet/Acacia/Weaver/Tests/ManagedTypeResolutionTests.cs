using System.Reflection;
using Mono.Cecil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    [Fact]
    public void Weaver_managed_type_constants_resolve_in_the_engine_module()
    {
        var pins = typeof(global::Acacia.Weaver.Weaver).Assembly
            .GetTypes()
            .Where(type => !IsCoverageTrackerType(type))
            .SelectMany(type => type.GetFields(
                BindingFlags.Public |
                BindingFlags.NonPublic |
                BindingFlags.Static |
                BindingFlags.DeclaredOnly))
            .Where(field =>
                field.IsLiteral &&
                !field.IsInitOnly &&
                field.FieldType == typeof(string) &&
                field.GetRawConstantValue() is string value &&
                IsEngineTypeName(value))
            .Select(field => new
            {
                Field = field,
                Value = (string)field.GetRawConstantValue()!,
            })
            .GroupBy(pin => pin.Value, StringComparer.Ordinal)
            .OrderBy(group => group.Key, StringComparer.Ordinal)
            .ToArray();

        Assert.NotEmpty(pins);
        using var engine = AssemblyDefinition.ReadAssembly(ReferencePaths[0]);
        foreach (var pin in pins)
        {
            string fields = string.Join(
                ", ",
                pin.Select(candidate =>
                    $"{candidate.Field.DeclaringType!.FullName}.{candidate.Field.Name}"));
            Assert.True(
                engine.MainModule.GetType(pin.Key) is not null,
                $"managed type pin '{pin.Key}' from {fields} did not resolve in Acacia.Engine");
        }
    }

    // Under `just coverage`, coverlet adds its tracker type to the weaver
    // assembly. That type is not the weaver's, and coverlet emits one of its
    // string constants without a value, so reflection cannot read it.
    private static bool IsCoverageTrackerType(Type type) =>
        string.Equals(type.Namespace, "Coverlet.Core.Instrumentation.Tracker", StringComparison.Ordinal);

    private static bool IsEngineTypeName(string value)
    {
        const string engineNamespacePrefix = "Acacia.Engine.";
        const string engineInterfacePrefix = "Acacia.Engine.I";

        // Namespace fragments, interface-prefix probes, and assembly filenames are
        // operational string fragments rather than metadata type names.
        return value.Length > engineNamespacePrefix.Length &&
            !string.Equals(value, engineInterfacePrefix, StringComparison.Ordinal) &&
            !value.EndsWith(".", StringComparison.Ordinal) &&
            !value.EndsWith(".dll", StringComparison.Ordinal) &&
            value.StartsWith(engineNamespacePrefix, StringComparison.Ordinal);
    }
}
