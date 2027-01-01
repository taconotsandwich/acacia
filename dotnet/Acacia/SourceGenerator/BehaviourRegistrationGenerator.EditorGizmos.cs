// The [DrawGizmo] methods an editor assembly declares, listed in its
// EditorDeclarations.g.cs table with the script type each one draws for.

using System.Collections.Generic;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string EditorViewportsNamespace = EditorNamespace + ".Viewports";
        private const int AllGizmoTypes = 3;

        // A drawer: the component or script it draws for, as the manifest names
        // it and (for typed C# script drawers) as code names it, the drawer's
        // metadata name, its GizmoType flags and the delegate expression that
        // calls it.
        private sealed class EditorGizmoModel : EditorDeclarationModel
        {
            public EditorGizmoModel(
                string component,
                string? componentCode,
                string typeName,
                string methodName,
                int type,
                string draw
            )
            {
                Component = component;
                ComponentCode = componentCode;
                TypeName = typeName;
                MethodName = methodName;
                Type = type;
                Draw = draw;
            }

            public string Component { get; }
            public string? ComponentCode { get; }
            public string TypeName { get; }
            public string MethodName { get; }
            public int Type { get; }
            public string Draw { get; }
        }

        private static bool IsDrawGizmoAttribute(INamedTypeSymbol attributeClass) =>
            attributeClass.Name == "DrawGizmoAttribute"
            && attributeClass.ContainingNamespace?.ToDisplayString() == EditorViewportsNamespace;

        private static bool IsViewportsType(ITypeSymbol type, string metadataName) =>
            type is INamedTypeSymbol named
            && named.OriginalDefinition.MetadataName == metadataName
            && named.ContainingNamespace?.ToDisplayString() == EditorViewportsNamespace;

        private static void AddEditorGizmo(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            AttributeData attribute
        )
        {
            if (attribute.ConstructorArguments.Length == 2)
            {
                AddDescriptorKeyEditorGizmo(compilation, scan, method, attribute);
                return;
            }

            const string label = "[DrawGizmo]";
            string name = method.ToDisplayString();
            bool shaped =
                method.Parameters.Length == 2
                && method.Parameters[0].RefKind == RefKind.None
                && method.Parameters[1].RefKind == RefKind.None
                && IsViewportsType(method.Parameters[0].Type, "GizmoTarget`1")
                && IsViewportsType(method.Parameters[1].Type, "GizmoType");
            INamedTypeSymbol? target = shaped
                ? ((INamedTypeSymbol)method.Parameters[0].Type).TypeArguments[0] as INamedTypeSymbol
                : null;
            int type =
                attribute.ConstructorArguments.Length == 1 && attribute.ConstructorArguments[0].Value is int flags
                    ? flags
                    : 0;

            string? error = null;
            if (!method.IsStatic || !method.ReturnsVoid || !shaped)
                error =
                    $"{label} method '{name}' must be static, return void and take (GizmoTarget<T> target, GizmoType "
                    + "type).";
            else if (
                method.IsGenericMethod
                || IsInGenericType(method.ContainingType)
                || target is null
                || IsInGenericType(target)
            )
                error =
                    $"{label} method '{name}' must not be generic, be declared in a generic type or draw for a generic "
                    + "script type.";
            else if (
                !compilation.IsSymbolAccessibleWithin(method.ContainingType, compilation.Assembly)
                || !compilation.IsSymbolAccessibleWithin(target, compilation.Assembly)
            )
                error =
                    $"{label} method '{name}' and its script type must be visible to their assembly; neither can be a "
                    + "private or protected nested type.";
            else if (type < 1 || type > AllGizmoTypes)
                error = $"{label} on '{name}' must name GizmoType.Selected, GizmoType.NotSelected or both.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return;
            }

            string containing = method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string componentCode = target!.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string draw = compilation.IsSymbolAccessibleWithin(method, compilation.Assembly)
                ? "static (target, type) => " + containing + "." + method.Name + "(target, type)"
                : "global::Acacia.Editor.CompilerServices.EditorDeclarationTable.StaticGizmo<"
                    + componentCode
                    + ">(typeof("
                    + containing
                    + "), "
                    + SymbolDisplay.FormatLiteral(method.Name, true)
                    + ")";
            scan.Gizmos.Add(
                scan.Owned(
                    new EditorGizmoModel(
                        componentCode.Replace("global::", string.Empty),
                        componentCode,
                        MetadataFullName(method.ContainingType),
                        method.Name,
                        type,
                        draw
                    ),
                    method
                )
            );
        }

        private static void AddDescriptorKeyEditorGizmo(
            Compilation compilation,
            EditorDeclarationScan scan,
            IMethodSymbol method,
            AttributeData attribute
        )
        {
            const string label = "[DrawGizmo]";
            string name = method.ToDisplayString();
            string? rawKey = attribute.ConstructorArguments[0].Value as string;
            int type = attribute.ConstructorArguments[1].Value is int flags ? flags : 0;
            bool shaped =
                method.Parameters.Length == 2
                && method.Parameters[0].RefKind == RefKind.None
                && method.Parameters[1].RefKind == RefKind.None
                && IsViewportsType(method.Parameters[0].Type, "GizmoTarget")
                && IsViewportsType(method.Parameters[1].Type, "GizmoType");

            string? error = null;
            if (!method.IsStatic || !method.ReturnsVoid || !shaped)
                error =
                    $"{label} method '{name}' with a component key must be static, return void and take "
                    + "(GizmoTarget target, GizmoType type).";
            else if (method.IsGenericMethod || IsInGenericType(method.ContainingType))
                error = $"{label} method '{name}' must not be generic or be declared in a generic type.";
            else if (!compilation.IsSymbolAccessibleWithin(method.ContainingType, compilation.Assembly))
                error =
                    $"{label} method '{name}' must be visible to its assembly; it cannot be a private or protected "
                    + "nested type.";
            else if (rawKey is null || string.IsNullOrWhiteSpace(rawKey) || rawKey != rawKey.Trim())
                error = $"{label} on '{name}' must name a non-empty component descriptor key.";
            else if (type < 1 || type > AllGizmoTypes)
                error = $"{label} on '{name}' must name GizmoType.Selected, GizmoType.NotSelected or both.";

            if (error is not null)
            {
                ReportEditorDeclaration(scan, method, error);
                return;
            }

            string containing = method.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string draw = compilation.IsSymbolAccessibleWithin(method, compilation.Assembly)
                ? "static (target, type) => " + containing + "." + method.Name + "(target, type)"
                : "global::Acacia.Editor.CompilerServices.EditorDeclarationTable.StaticGizmo(typeof("
                    + containing
                    + "), "
                    + SymbolDisplay.FormatLiteral(method.Name, true)
                    + ")";
            scan.Gizmos.Add(
                scan.Owned(
                    new EditorGizmoModel(
                        rawKey!,
                        null,
                        MetadataFullName(method.ContainingType),
                        method.Name,
                        type,
                        draw
                    ),
                    method
                )
            );
        }

        // The run order of one component type's drawers: type full name, then
        // method name, both ordinal.
        private static void SortEditorGizmos(List<EditorGizmoModel> gizmos) =>
            gizmos.Sort(
                (left, right) =>
                {
                    int byType = string.CompareOrdinal(left.TypeName, right.TypeName);
                    return byType != 0 ? byType : string.CompareOrdinal(left.MethodName, right.MethodName);
                }
            );

        private static void AppendEditorGizmos(StringBuilder sb, EditorDeclarationScan scan)
        {
            foreach (EditorGizmoModel gizmo in scan.Gizmos)
            {
                sb.Append(TableCall(gizmo));
                if (gizmo.ComponentCode is not null)
                    sb.Append("Gizmo<").Append(gizmo.ComponentCode).Append(">(");
                else
                    sb.Append("Gizmo(");
                sb.Append(SymbolDisplay.FormatLiteral(gizmo.Component, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(gizmo.TypeName, true))
                    .Append(", ")
                    .Append(SymbolDisplay.FormatLiteral(gizmo.MethodName, true))
                    .Append(", ")
                    .Append("(global::Acacia.Editor.Viewports.GizmoType)")
                    .Append(gizmo.Type.ToString(System.Globalization.CultureInfo.InvariantCulture))
                    .Append(", ")
                    .Append(gizmo.Draw)
                    .AppendLine(");");
            }
        }
    }
}
