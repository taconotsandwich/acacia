using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    /// <summary>
    /// A base's woven accessors bake its offsets and field IDs, and run against the blob of
    /// whichever script derives from it. Each script's layout must therefore start with its
    /// base's, record for record. The generator lays fields out that way; this refuses a
    /// hierarchy where it could not, because the failure would otherwise be two fields
    /// silently sharing bytes.
    /// </summary>
    private static void ValidateInheritedLayouts(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> scriptTypes
    )
    {
        Dictionary<string, string[]> localTables = scriptTypes.ToDictionary(
            type => type.FullName,
            type => SplitWovenTable(type.WovenFieldTable),
            StringComparer.Ordinal
        );

        foreach (CanonicalTypeMetadata script in scriptTypes)
        {
            TypeDefinition type = ResolveLocalManifestTypeDefinition(module, script);
            var ownRecords = new HashSet<string>(localTables[script.FullName], StringComparer.Ordinal);
            for (
                TypeDefinition? ancestor = type.BaseType?.Resolve();
                ancestor is not null && !IsExactEngineType(ancestor, AcaciaScriptFullName);
                ancestor = ancestor.BaseType?.Resolve()
            )
            {
                bool crossAssembly = ancestor.Module != module;
                foreach (string record in WovenRecordsOf(ancestor, crossAssembly, localTables))
                {
                    string[] parts = record.Split(':');
                    string fieldName = parts[1];
                    bool isDynamic = parts[3] == "0";
                    if (isDynamic && crossAssembly)
                    {
                        throw CrossAssemblyFieldError(script.FullName, fieldName, ancestor);
                    }

                    if (!isDynamic && !ownRecords.Contains(record))
                    {
                        throw new WeaverException(
                            $"script '{script.FullName}' does not keep field '{fieldName}' of its base "
                                + $"'{ancestor.FullName}' where the base's accessors look for it (expected "
                                + $"'{record}'). A script's layout must start with its base's, so a base field "
                                + "cannot be hidden with `new` or kept private from the script deriving from it."
                        );
                    }
                }
            }
        }
    }

    private static IEnumerable<string> WovenRecordsOf(
        TypeDefinition type,
        bool crossAssembly,
        IReadOnlyDictionary<string, string[]> localTables
    )
    {
        if (crossAssembly)
        {
            return type
                .CustomAttributes.Where(attribute => attribute.AttributeType.FullName == WovenFieldsAttributeFullName)
                .SelectMany(attribute => SplitWovenTable((string)attribute.ConstructorArguments[2].Value));
        }

        return localTables.TryGetValue(type.FullName.Replace('/', '.'), out string[]? records)
            ? records
            : Array.Empty<string>();
    }

    private static string[] SplitWovenTable(string table)
    {
        return table.Split(';', StringSplitOptions.RemoveEmptyEntries);
    }
}
