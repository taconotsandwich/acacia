using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using EditorIcons = Acacia.Tooling.EditorIcons;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static readonly DiagnosticDescriptor InvalidClassAttributeRule = new DiagnosticDescriptor(
            id: "ACACIA016",
            title: "Invalid script class attribute",
            messageFormat: "Script '{0}' has an invalid class attribute: {1}",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        private static void ReportClassAttributeViolations(
            SourceProductionContext context,
            IReadOnlyList<BehaviourInfo> behaviours
        )
        {
            foreach (BehaviourInfo behaviour in behaviours)
            {
                foreach (ClassAttributeViolation violation in behaviour.ClassAttributeViolations)
                {
                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            InvalidClassAttributeRule,
                            violation.Location ?? behaviour.Location,
                            behaviour.FullyQualifiedName,
                            violation.Reason
                        )
                    );
                }
            }
        }

        /// <summary>
        /// Reads the script's own <c>[AddComponentMenu]</c>,
        /// <c>[HideInAddComponentMenu]</c>, <c>[HelpURL]</c>, <c>[Icon]</c> and
        /// <c>[SelectionBase]</c>; none is inherited. An argument the script cannot carry is recorded in
        /// <paramref name="violations"/> and left out of the presentation, so
        /// emission stays well formed.
        /// </summary>
        private static ScriptPresentationInfo ReadPresentation(
            INamedTypeSymbol symbol,
            List<ClassAttributeViolation> violations
        )
        {
            string? menuPath = null;
            int menuOrder = 0;
            AttributeData? hide = null;
            string? helpUrl = null;
            string? icon = EditorIcons.Script;
            bool selectionBase = false;
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (
                    GeneratorTypes.IsExactEngineType(attr.AttributeClass, "AddComponentMenuAttribute")
                    && attr.ConstructorArguments.Length == 1
                )
                {
                    string? path = attr.ConstructorArguments[0].Value as string;
                    string? reason = EditorDeclarationValidation.MenuPathError(path);
                    if (reason != null)
                    {
                        violations.Add(
                            new ClassAttributeViolation(
                                "[AddComponentMenu] path " + GeneratorStrings.Quote(path) + " is invalid: " + reason,
                                AttributeLocation(attr)
                            )
                        );
                    }
                    else
                    {
                        menuPath = path;
                    }
                    foreach (KeyValuePair<string, TypedConstant> named in attr.NamedArguments)
                    {
                        if (named.Key == "Order" && named.Value.Value is int order)
                            menuOrder = order;
                    }
                }
                else if (GeneratorTypes.IsExactEngineType(attr.AttributeClass, "HideInAddComponentMenuAttribute"))
                {
                    hide = attr;
                }
                else if (GeneratorTypes.IsExactEngineType(attr.AttributeClass, "SelectionBaseAttribute"))
                {
                    selectionBase = true;
                }
                else if (
                    GeneratorTypes.IsExactEngineType(attr.AttributeClass, "HelpURLAttribute")
                    && attr.ConstructorArguments.Length == 1
                )
                {
                    string? url = attr.ConstructorArguments[0].Value as string;
                    if (EditorDeclarationValidation.IsAbsoluteHttpUrl(url))
                    {
                        helpUrl = url;
                    }
                    else
                    {
                        violations.Add(
                            new ClassAttributeViolation(
                                "[HelpURL] "
                                    + GeneratorStrings.Quote(url)
                                    + " is not an absolute http:// or "
                                    + "https:// URL with a host and no whitespace",
                                AttributeLocation(attr)
                            )
                        );
                    }
                }
                else if (
                    GeneratorTypes.IsExactEngineType(attr.AttributeClass, "IconAttribute")
                    && attr.ConstructorArguments.Length == 1
                )
                {
                    string? path = attr.ConstructorArguments[0].Value as string;
                    string? reason =
                        path != null && EditorIcons.Name(path) != null
                            ? null
                            : EditorDeclarationValidation.ProjectAssetPathError(path);
                    if (reason != null)
                    {
                        violations.Add(
                            new ClassAttributeViolation(
                                "[Icon] path "
                                    + GeneratorStrings.Quote(path)
                                    + " is not a project asset path: "
                                    + reason,
                                AttributeLocation(attr)
                            )
                        );
                    }
                    else
                    {
                        icon = path;
                    }
                }
            }
            if (hide != null && menuPath != null)
            {
                violations.Add(
                    new ClassAttributeViolation(
                        "[HideInAddComponentMenu] leaves the script out of the Add Component menu, "
                            + "so it cannot also carry an [AddComponentMenu] path",
                        AttributeLocation(hide)
                    )
                );
                menuPath = null;
            }
            return new ScriptPresentationInfo(menuPath, menuOrder, hide != null, helpUrl, icon, selectionBase);
        }

        /// <summary>
        /// Reads <c>[RequireComponent]</c> on the script and on every base class,
        /// since the attribute is inherited, once per descriptor key. A required
        /// script carries the type id it registers under, so the runtime can stage
        /// it before the dependent; a native component is named by its key alone.
        /// </summary>
        private static List<RequiredComponentInfo> ReadRequiredComponents(INamedTypeSymbol symbol)
        {
            var required = new List<RequiredComponentInfo>();
            var keys = new HashSet<string>(StringComparer.Ordinal);
            for (INamedTypeSymbol? current = symbol; current != null; current = current.BaseType)
            {
                foreach (AttributeData attr in current.GetAttributes())
                {
                    if (
                        !GeneratorTypes.IsExactEngineType(attr.AttributeClass, "RequireComponentAttribute")
                        || attr.ConstructorArguments.Length != 1
                        || attr.ConstructorArguments[0].Value is not INamedTypeSymbol requiredType
                    )
                    {
                        continue;
                    }
                    string key = DescriptorKeyForComponentType(requiredType);
                    if (!keys.Add(key))
                        continue;
                    ulong? scriptTypeId = null;
                    if (GeneratorTypes.InheritsFrom(requiredType, BehaviourName))
                    {
                        scriptTypeId = GeneratorTypes.TypeId(requiredType.CanonicalName());
                    }
                    required.Add(new RequiredComponentInfo(key, scriptTypeId));
                }
            }
            return required;
        }

        private static Location? AttributeLocation(AttributeData attr) =>
            attr.ApplicationSyntaxReference?.GetSyntax().GetLocation();

        /// <summary>
        /// The descriptor category JSON and display name a script's menu path
        /// places it under: <c>Group/Name</c> is the custom category
        /// <c>Group</c> and the name <c>Name</c> (a group may itself hold
        /// <c>/</c>), a one-segment path is that name in the Scripting
        /// category, and no path keeps the script's simple name there. The
        /// editor's native behaviour manifest lowers a Rust script's
        /// <c>menu</c> the same way.
        /// </summary>
        private static (string CategoryJson, string DisplayName) MenuPlacement(
            ScriptPresentationInfo presentation,
            string simpleName
        )
        {
            string? path = presentation.MenuPath;
            if (path == null)
                return ("\"scripting\"", simpleName);
            int split = path.LastIndexOf('/');
            if (split < 0)
                return ("\"scripting\"", path);
            return (
                "{\"custom\":" + GeneratorStrings.JsonString(path.Substring(0, split)) + "}",
                path.Substring(split + 1)
            );
        }
    }
}
