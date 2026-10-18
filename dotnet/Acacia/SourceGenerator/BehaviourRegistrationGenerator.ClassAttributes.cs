using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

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
            isEnabledByDefault: true);

        private static void ReportClassAttributeViolations(
            SourceProductionContext context,
            IReadOnlyList<BehaviourInfo> behaviours)
        {
            foreach (BehaviourInfo behaviour in behaviours)
            {
                foreach (ClassAttributeViolation violation in behaviour.ClassAttributeViolations)
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        InvalidClassAttributeRule,
                        violation.Location ?? behaviour.Location,
                        behaviour.FullyQualifiedName,
                        violation.Reason));
                }
            }
        }

        /// <summary>
        /// Reads the script's own <c>[AddComponentMenu]</c> and
        /// <c>[HideInAddComponentMenu]</c>; neither is inherited. An argument
        /// the script cannot carry is recorded in <paramref name="violations"/>
        /// and left out of the presentation, so emission stays well formed.
        /// </summary>
        private static ScriptPresentationInfo ReadPresentation(
            INamedTypeSymbol symbol,
            List<ClassAttributeViolation> violations)
        {
            string? menuPath = null;
            int menuOrder = 0;
            AttributeData? hide = null;
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (IsExactEngineType(attr.AttributeClass, "AddComponentMenuAttribute") &&
                    attr.ConstructorArguments.Length == 1)
                {
                    string? path = attr.ConstructorArguments[0].Value as string;
                    string? reason = MenuPathError(path);
                    if (reason != null)
                    {
                        violations.Add(new ClassAttributeViolation(
                            "[AddComponentMenu] path " + QuoteLiteral(path) + " is invalid: " + reason,
                            AttributeLocation(attr)));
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
                else if (IsExactEngineType(attr.AttributeClass, "HideInAddComponentMenuAttribute"))
                {
                    hide = attr;
                }
            }
            if (hide != null && menuPath != null)
            {
                violations.Add(new ClassAttributeViolation(
                    "[HideInAddComponentMenu] leaves the script out of the Add Component menu, " +
                    "so it cannot also carry an [AddComponentMenu] path",
                    AttributeLocation(hide)));
                menuPath = null;
            }
            return new ScriptPresentationInfo(menuPath, menuOrder, hide != null);
        }

        /// <summary>
        /// Why <paramref name="path"/> is not an Add Component menu path (one or
        /// more <c>/</c>-separated segments, each nonempty and unpadded), or null
        /// when it is one. The Rust <c>#[script(menu = ...)]</c> applies the same rule.
        /// </summary>
        private static string? MenuPathError(string? path)
        {
            if (path == null)
                return "it must be a string";
            string[] segments = path.Split('/');
            if (segments.Any(segment => segment.Trim().Length == 0))
                return "every '/'-separated segment must be nonempty";
            if (segments.Any(segment => segment.Trim() != segment))
                return "segments must not start or end with whitespace";
            return null;
        }

        private static string QuoteLiteral(string? value) =>
            value == null ? "null" : SymbolDisplay.FormatLiteral(value, true);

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
            string simpleName)
        {
            string? path = presentation.MenuPath;
            if (path == null)
                return ("\"scripting\"", simpleName);
            int split = path.LastIndexOf('/');
            if (split < 0)
                return ("\"scripting\"", path);
            return ("{\"custom\":" + JsonString(path.Substring(0, split)) + "}", path.Substring(split + 1));
        }
    }
}
