// Lists the graph authoring extensions an assembly declares with class
// attributes: [GraphSchema], [GraphLiveAdapter] and [GraphNodePreviewProvider].
// Each one is emitted into EditorDeclarations.g.cs with a factory delegate so
// the editor discovers domains without reflecting over plugin assemblies.

using System;
using System.Collections.Generic;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorGraphsNamespace = EditorNamespace + ".Graphs";

        private sealed class EditorGraphExtensionModel : EditorDeclarationModel
        {
            public EditorGraphExtensionModel(string domain, string codeName)
            {
                Domain = domain;
                CodeName = codeName;
            }

            public string Domain { get; }
            public string CodeName { get; }
        }

        private static void AddEditorGraphSchema(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> domains,
            INamedTypeSymbol? baseType,
            INamedTypeSymbol type
        )
        {
            AddEditorGraphExtension(
                compilation,
                scan,
                scan.GraphSchemas,
                domains,
                baseType,
                type,
                "GraphSchemaAttribute",
                "[GraphSchema] class",
                EditorGraphsNamespace + ".GraphSchemaProvider"
            );
        }

        private static void AddEditorGraphLiveAdapter(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> domains,
            INamedTypeSymbol? baseType,
            INamedTypeSymbol type
        )
        {
            AddEditorGraphExtension(
                compilation,
                scan,
                scan.GraphLiveAdapters,
                domains,
                baseType,
                type,
                "GraphLiveAdapterAttribute",
                "[GraphLiveAdapter] class",
                EditorGraphsNamespace + ".GraphLiveAdapter"
            );
        }

        private static void AddEditorGraphNodePreviewProvider(
            Compilation compilation,
            EditorDeclarationScan scan,
            HashSet<string> domains,
            INamedTypeSymbol? baseType,
            INamedTypeSymbol type
        )
        {
            AddEditorGraphExtension(
                compilation,
                scan,
                scan.GraphNodePreviewProviders,
                domains,
                baseType,
                type,
                "GraphNodePreviewProviderAttribute",
                "[GraphNodePreviewProvider] class",
                EditorGraphsNamespace + ".GraphNodePreviewProvider"
            );
        }

        private static void AddEditorGraphExtension(
            Compilation compilation,
            EditorDeclarationScan scan,
            List<EditorGraphExtensionModel> destination,
            HashSet<string> seenDomains,
            INamedTypeSymbol? baseType,
            INamedTypeSymbol type,
            string attributeName,
            string label,
            string baseName
        )
        {
            AttributeData? attribute = EditorClassAttribute(type, attributeName, EditorGraphsNamespace);
            if (attribute is null)
            {
                return;
            }

            string name = type.ToDisplayString();
            string? domain =
                attribute.ConstructorArguments.Length == 1 ? attribute.ConstructorArguments[0].Value as string : null;
            string? error = EditorClassDeclarationError(compilation, type, baseType, label, baseName);
            if (error is null && GraphDomainKeyError(domain) is string domainError)
            {
                error = $"{label} '{name}': {domainError}";
            }

            if (error is null && !seenDomains.Add(domain!))
            {
                error = $"{label} '{name}': graph domain '{domain}' is already declared in this assembly.";
            }

            if (error is not null)
            {
                ReportEditorDeclaration(scan, type, error);
                return;
            }

            destination.Add(
                scan.Owned(
                    new EditorGraphExtensionModel(
                        domain!,
                        type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    ),
                    type
                )
            );
        }

        private static string? GraphDomainKeyError(string? domain)
        {
            if (string.IsNullOrEmpty(domain))
            {
                return "graph domain must not be empty.";
            }

            if (!string.Equals(domain!.Trim(), domain, StringComparison.Ordinal))
            {
                return $"graph domain '{domain}' must not have leading or trailing whitespace.";
            }

            foreach (char ch in domain)
            {
                if (ch > 0x7F || char.IsControl(ch))
                {
                    return $"graph domain '{domain}' must contain printable ASCII characters only.";
                }
            }

            return null;
        }

        private static void AppendEditorGraphExtensions(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorGraphExtensionModel schema in scan.GraphSchemas)
            {
                sb.Append(TableCall(schema))
                    .Append("GraphSchema(")
                    .Append(SymbolDisplay.FormatLiteral(schema.Domain, true))
                    .Append(", static () => new ")
                    .Append(schema.CodeName)
                    .AppendLine("());");
            }

            foreach (EditorGraphExtensionModel adapter in scan.GraphLiveAdapters)
            {
                sb.Append(TableCall(adapter))
                    .Append("GraphLiveAdapter(")
                    .Append(SymbolDisplay.FormatLiteral(adapter.Domain, true))
                    .Append(", static () => new ")
                    .Append(adapter.CodeName)
                    .AppendLine("());");
            }

            foreach (EditorGraphExtensionModel provider in scan.GraphNodePreviewProviders)
            {
                sb.Append(TableCall(provider))
                    .Append("GraphNodePreviewProvider(")
                    .Append(SymbolDisplay.FormatLiteral(provider.Domain, true))
                    .Append(", static () => new ")
                    .Append(provider.CodeName)
                    .AppendLine("());");
            }
        }
    }
}
