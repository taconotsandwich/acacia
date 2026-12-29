// Lists the FieldDrawer subclasses an assembly declares with
// [CustomFieldDrawer(typeof(TAttribute))], keyed by the descriptor key of
// the inspector attribute each one draws: the key the attribute carries
// into the descriptor of every field it is on. An assembly has at most one
// drawer per attribute type; the editor picks between assemblies by level
// (project over package over engine).

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string FieldDrawerBase = EditorNamespace + ".Inspection.FieldDrawer";
        private const string CustomFieldDrawerAttributeName =
            EditorNamespace + ".Inspection.CustomFieldDrawerAttribute";

        private sealed class EditorFieldDrawerModel : EditorDeclarationModel
        {
            public EditorFieldDrawerModel(
                string attribute,
                string attributeName,
                string typeName,
                string codeName,
                string displayName,
                bool supportsMultiEdit,
                Location location
            )
            {
                Attribute = attribute;
                AttributeName = attributeName;
                TypeName = typeName;
                CodeName = codeName;
                DisplayName = displayName;
                SupportsMultiEdit = supportsMultiEdit;
                Location = location;
            }

            // The descriptor key of the drawn attribute.
            public string Attribute { get; }
            public string AttributeName { get; }
            public string TypeName { get; }
            public string CodeName { get; }
            public string DisplayName { get; }
            public bool SupportsMultiEdit { get; }
            public Location Location { get; }
        }

        // The key an InspectorAttribute subclass names itself by in a field's
        // descriptor, and a drawer names what it draws by.
        private static string InspectorAttributeKey(INamedTypeSymbol attribute) =>
            ScriptDescriptorKey(attribute.ClrName());

        private static void AddFieldDrawer(
            Compilation compilation,
            EditorDeclarationScan scan,
            INamedTypeSymbol type,
            INamedTypeSymbol drawerBase,
            INamedTypeSymbol? drawerAttribute
        )
        {
            AttributeData? declared = drawerAttribute is null
                ? null
                : type.GetAttributes()
                    .FirstOrDefault(attribute =>
                        SymbolEqualityComparer.Default.Equals(attribute.AttributeClass, drawerAttribute)
                    );
            string name = type.ToDisplayString();
            if (!InheritsFrom(type, drawerBase))
            {
                if (declared is not null)
                    ReportEditorDeclaration(scan, type, $"'{name}' has [CustomFieldDrawer] but is not a FieldDrawer.");
                return;
            }

            if (type.IsAbstract)
                return;

            INamedTypeSymbol? drawn = declared is { ConstructorArguments: { Length: 1 } }
                ? declared.ConstructorArguments[0].Value as INamedTypeSymbol
                : null;
            string? error = null;
            if (drawn is null || drawn.TypeKind == TypeKind.Error)
                error =
                    $"Field drawer '{name}' must name the attribute it draws with [CustomFieldDrawer(typeof(...))].";
            else if (!GeneratorTypes.InheritsFrom(drawn, "InspectorAttribute"))
                error = $"Field drawer '{name}' draws '{drawn.ToDisplayString()}', which is not an InspectorAttribute.";
            else if (drawn.IsAbstract)
                error =
                    $"Field drawer '{name}' draws '{drawn.ToDisplayString()}', which is abstract and so on no field.";
            else if (IsInGenericType(type))
                error = $"Field drawer '{name}' must not be generic.";
            else if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                error =
                    $"Field drawer '{name}' must be visible to its assembly; it cannot be a private or protected "
                    + "nested type.";
            else if (!GeneratorTypes.HasCallableParameterlessConstructor(type, compilation))
                error = $"Field drawer '{name}' must have a public or internal parameterless constructor.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, error);
                return;
            }

            scan.FieldDrawers.Add(
                scan.Owned(
                    new EditorFieldDrawerModel(
                        InspectorAttributeKey(drawn!),
                        drawn!.ToDisplayString(),
                        MetadataFullName(type),
                        type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        name,
                        NamedBoolArgument(declared, "SupportsMultiEdit"),
                        type.Locations.FirstOrDefault() ?? Location.None
                    ),
                    type
                )
            );
        }

        // Reports every attribute type with more than one drawer and drops
        // all of them, so a load never picks one by declaration order.
        private static void SortFieldDrawers(EditorDeclarationScan scan)
        {
            var duplicated = new HashSet<string>(StringComparer.Ordinal);
            foreach (
                IGrouping<string, EditorFieldDrawerModel> group in scan
                    .FieldDrawers.GroupBy(drawer => drawer.Attribute, StringComparer.Ordinal)
                    .Where(group => group.Count() > 1)
            )
            {
                List<EditorFieldDrawerModel> drawers = group
                    .OrderBy(drawer => drawer.DisplayName, StringComparer.Ordinal)
                    .ToList();
                EditorFieldDrawerModel last = drawers[drawers.Count - 1];
                string names =
                    string.Join(", ", drawers.Take(drawers.Count - 1).Select(drawer => $"'{drawer.DisplayName}'"))
                    + $" and '{last.DisplayName}'";
                string verb = drawers.Count == 2 ? "both draw" : "all draw";
                scan.Diagnostics.Add(
                    Diagnostic.Create(
                        InvalidEditorDeclarationRule,
                        last.Location,
                        $"{names} {verb} '{last.AttributeName}'; an assembly may declare one FieldDrawer per attribute "
                            + "type."
                    )
                );
                duplicated.Add(group.Key);
            }

            scan.FieldDrawers.RemoveAll(drawer => duplicated.Contains(drawer.Attribute));
            scan.FieldDrawers.Sort((left, right) => string.CompareOrdinal(left.Attribute, right.Attribute));
        }

        private static void AppendFieldDrawers(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorFieldDrawerModel drawer in scan.FieldDrawers)
            {
                sb.Append(TableCall(drawer))
                    .Append("FieldDrawer(")
                    .Append(SymbolDisplay.FormatLiteral(drawer.Attribute, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(drawer.TypeName, true))
                    .Append(", static () => new ")
                    .Append(drawer.CodeName)
                    .Append("(), ")
                    .Append(drawer.SupportsMultiEdit ? "true" : "false")
                    .AppendLine(");");
            }
        }
    }
}
