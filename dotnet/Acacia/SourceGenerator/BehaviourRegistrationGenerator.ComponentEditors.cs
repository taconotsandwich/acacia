// Lists the ComponentEditor<T> subclasses an assembly declares, keyed by the
// descriptor key of the component each one edits. An assembly has at most
// one editor per component type; the editor picks between assemblies by
// level (project over package over engine).

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string ComponentEditorUntypedBase = EditorNamespace + ".Inspection.ComponentEditor";
        private const string ComponentEditorBase = EditorNamespace + ".Inspection.ComponentEditor`1";
        private const string CustomComponentEditorAttributeName =
            EditorNamespace + ".Inspection.CustomComponentEditorAttribute";

        private sealed class EditorComponentEditorModel : EditorDeclarationModel
        {
            public EditorComponentEditorModel(
                string componentType,
                string componentName,
                string typeName,
                string codeName,
                string displayName,
                bool supportsMultiEdit,
                Location location
            )
            {
                ComponentType = componentType;
                ComponentName = componentName;
                TypeName = typeName;
                CodeName = codeName;
                DisplayName = displayName;
                SupportsMultiEdit = supportsMultiEdit;
                Location = location;
            }

            // The descriptor key of the edited component.
            public string ComponentType { get; }
            public string ComponentName { get; }
            public string TypeName { get; }
            public string CodeName { get; }
            public string DisplayName { get; }
            public bool SupportsMultiEdit { get; }
            public Location Location { get; }
        }

        private static bool NamedBoolArgument(AttributeData? attribute, string name) =>
            attribute is not null
            && attribute.NamedArguments.FirstOrDefault(arg => arg.Key == name).Value.Value is true;

        private static void AddComponentEditor(
            Compilation compilation,
            EditorDeclarationScan scan,
            INamedTypeSymbol type,
            INamedTypeSymbol? editorUntypedBase,
            INamedTypeSymbol? editorBase,
            INamedTypeSymbol? editorAttribute
        )
        {
            if (type.IsAbstract)
                return;

            AttributeData? declared = editorAttribute is null
                ? null
                : type.GetAttributes()
                    .FirstOrDefault(attribute =>
                        SymbolEqualityComparer.Default.Equals(attribute.AttributeClass, editorAttribute)
                    );
            ITypeSymbol? component = editorBase is null ? null : EditedComponentType(type, editorBase);
            if (component is not null)
            {
                AddTypedComponentEditor(compilation, scan, type, component, declared);
                return;
            }

            if (editorUntypedBase is not null && InheritsFrom(type, editorUntypedBase))
            {
                AddDescriptorKeyComponentEditor(compilation, scan, type, declared);
                return;
            }

            if (declared is not null)
            {
                ReportEditorDeclaration(
                    scan,
                    type,
                    $"'{type.ToDisplayString()}' declares [CustomComponentEditor] but does not derive from "
                        + "ComponentEditor."
                );
            }
        }

        private static void AddTypedComponentEditor(
            Compilation compilation,
            EditorDeclarationScan scan,
            INamedTypeSymbol type,
            ITypeSymbol component,
            AttributeData? declared
        )
        {
            INamedTypeSymbol? attributedType = declared is { ConstructorArguments: { Length: 1 } }
                ? declared.ConstructorArguments[0].Value as INamedTypeSymbol
                : null;
            bool declaredDescriptorKey =
                declared is { ConstructorArguments: { Length: 1 } } && declared.ConstructorArguments[0].Value is string;
            string name = type.ToDisplayString();
            string? error = null;
            if (IsInGenericType(type))
                error = $"Component editor '{name}' must not be generic.";
            else if (component is not INamedTypeSymbol script || !GeneratorTypes.InheritsFrom(script, BehaviourName))
                error =
                    $"Component editor '{name}' edits '{component.ToDisplayString()}', which is not an AcaciaScript.";
            else if (declaredDescriptorKey)
                error =
                    $"Component editor '{name}' uses a descriptor key in [CustomComponentEditor] but derives from "
                    + $"ComponentEditor<{component.ToDisplayString()}>; derive directly from ComponentEditor to target "
                    + "a descriptor key.";
            else if (declared is not null && !SymbolEqualityComparer.Default.Equals(attributedType, component))
                error =
                    $"Component editor '{name}' targets '{attributedType?.ToDisplayString() ?? "unknown"}' in "
                    + $"[CustomComponentEditor] but derives from ComponentEditor<{component.ToDisplayString()}>.";
            else if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                error =
                    $"Component editor '{name}' must be visible to its assembly; it cannot be a private or protected "
                    + "nested type.";
            else if (!GeneratorTypes.HasCallableParameterlessConstructor(type, compilation))
                error = $"Component editor '{name}' must have a public or internal parameterless constructor.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, error);
                return;
            }

            scan.ComponentEditors.Add(
                scan.Owned(
                    new EditorComponentEditorModel(
                        DescriptorKeyForComponentType((INamedTypeSymbol)component),
                        component.ToDisplayString(),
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

        private static void AddDescriptorKeyComponentEditor(
            Compilation compilation,
            EditorDeclarationScan scan,
            INamedTypeSymbol type,
            AttributeData? declared
        )
        {
            string name = type.ToDisplayString();
            bool hasKeyArg =
                declared is { ConstructorArguments: { Length: 1 } } && declared.ConstructorArguments[0].Value is string;
            string? rawKey = hasKeyArg ? (string?)declared!.ConstructorArguments[0].Value : null;
            string? error = null;
            if (IsInGenericType(type))
                error = $"Component editor '{name}' must not be generic.";
            else if (declared is null)
                error =
                    $"Component editor '{name}' derives from ComponentEditor and must declare "
                    + "[CustomComponentEditor(\"...\")] with a component descriptor key.";
            else if (!hasKeyArg)
                error =
                    $"Component editor '{name}' derives from ComponentEditor and must pass a descriptor key string "
                    + "to [CustomComponentEditor]; derive from ComponentEditor<T> to target a C# script type.";
            else if (rawKey is null || string.IsNullOrWhiteSpace(rawKey) || rawKey != rawKey.Trim())
                error =
                    $"Component editor '{name}' must declare a non-empty component descriptor key in "
                    + "[CustomComponentEditor].";
            else if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                error =
                    $"Component editor '{name}' must be visible to its assembly; it cannot be a private or protected "
                    + "nested type.";
            else if (!GeneratorTypes.HasCallableParameterlessConstructor(type, compilation))
                error = $"Component editor '{name}' must have a public or internal parameterless constructor.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, error);
                return;
            }

            scan.ComponentEditors.Add(
                scan.Owned(
                    new EditorComponentEditorModel(
                        rawKey!,
                        rawKey!,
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

        // The T of the ComponentEditor<T> that `type` derives from, if any.
        private static ITypeSymbol? EditedComponentType(INamedTypeSymbol type, INamedTypeSymbol editorBase)
        {
            for (INamedTypeSymbol? current = type.BaseType; current is not null; current = current.BaseType)
            {
                if (SymbolEqualityComparer.Default.Equals(current.OriginalDefinition, editorBase))
                    return current.TypeArguments[0];
            }

            return null;
        }

        // Reports every component type with more than one editor and drops
        // all of them, so a load never picks one by declaration order.
        private static void SortComponentEditors(EditorDeclarationScan scan)
        {
            var duplicated = new HashSet<string>(StringComparer.Ordinal);
            foreach (
                IGrouping<string, EditorComponentEditorModel> group in scan
                    .ComponentEditors.GroupBy(editor => editor.ComponentType, StringComparer.Ordinal)
                    .Where(group => group.Count() > 1)
            )
            {
                List<EditorComponentEditorModel> editors = group
                    .OrderBy(editor => editor.DisplayName, StringComparer.Ordinal)
                    .ToList();
                EditorComponentEditorModel last = editors[editors.Count - 1];
                string names =
                    string.Join(", ", editors.Take(editors.Count - 1).Select(editor => $"'{editor.DisplayName}'"))
                    + $" and '{last.DisplayName}'";
                string verb = editors.Count == 2 ? "both edit" : "all edit";
                scan.Diagnostics.Add(
                    Diagnostic.Create(
                        InvalidEditorDeclarationRule,
                        last.Location,
                        $"{names} {verb} '{last.ComponentName}'; an assembly may declare one ComponentEditor<T> per "
                            + "component type."
                    )
                );
                duplicated.Add(group.Key);
            }

            scan.ComponentEditors.RemoveAll(editor => duplicated.Contains(editor.ComponentType));
            scan.ComponentEditors.Sort((left, right) => string.CompareOrdinal(left.ComponentType, right.ComponentType));
        }
    }
}
