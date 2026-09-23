using System;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public sealed class AnimationPropertyGenerator : IIncrementalGenerator
    {
        private static readonly DiagnosticDescriptor InvalidBinding = new DiagnosticDescriptor(
            "ACACIA901", "Invalid animation property binding",
            "Animation track '{0}' cannot target '{1}': {2}",
            "Acacia.Animation", DiagnosticSeverity.Error, isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            var bindings = context.SyntaxProvider.ForAttributeWithMetadataName(
                "Acacia.Engine.Timeline.AnimationPropertyAttribute",
                static (node, _) => node is ClassDeclarationSyntax,
                static (syntax, _) => syntax);
            context.RegisterSourceOutput(bindings, static (output, syntax) => Emit(output, syntax));
        }

        private static void Emit(SourceProductionContext output, GeneratorAttributeSyntaxContext context)
        {
            var track = (INamedTypeSymbol)context.TargetSymbol;
            var attribute = context.Attributes[0];
            if (attribute.AttributeClass?.ContainingAssembly.Name != "Acacia.Engine")
                return;
            var component = attribute.ConstructorArguments.ElementAtOrDefault(0).Value as INamedTypeSymbol;
            var memberName = attribute.ConstructorArguments.ElementAtOrDefault(1).Value as string;
            string target = (component?.ToDisplayString() ?? "<missing component>") + "." + memberName;
            void Reject(string reason) => output.ReportDiagnostic(Diagnostic.Create(
                InvalidBinding, context.TargetNode.GetLocation(), track.ToDisplayString(), target, reason));

            if (track.IsStatic || track.IsAbstract || track.Arity != 0 || track.ContainingType != null ||
                track.BaseType?.SpecialType != SpecialType.System_Object ||
                track.DeclaringSyntaxReferences.Any(reference =>
                    reference.GetSyntax() is not ClassDeclarationSyntax declaration ||
                    !declaration.Modifiers.Any(SyntaxKind.PartialKeyword)))
            {
                Reject("declare a non-abstract, non-generic, top-level partial class without a base class");
                return;
            }
            if (!track.InstanceConstructors.Any(constructor =>
                    constructor.Parameters.IsEmpty && constructor.DeclaredAccessibility == Accessibility.Public))
            {
                Reject("the track class needs a public parameterless constructor");
                return;
            }
            var compilation = context.SemanticModel.Compilation;
            // A timeline names the track by this, like Type.FullName names the class at run time.
            string typeName = MetadataName(track);
            var builtInTypes = compilation.GetTypeByMetadataName("Acacia.Engine.Timeline.BuiltinTrackTypeId");
            if (builtInTypes != null && builtInTypes.GetMembers(typeName).Any(field => field is IFieldSymbol { HasConstantValue: true }))
            {
                Reject("its type name '" + typeName + "' is a built-in timeline track type name");
                return;
            }
            if (component == null || component.IsUnboundGenericType ||
                !DerivesFrom(component, compilation.GetTypeByMetadataName("Acacia.Engine.Component")))
            {
                Reject("the target type must derive from Acacia.Engine.Component");
                return;
            }
            ISymbol? member = null;
            for (var current = component; current != null && member == null; current = current.BaseType)
                member = current.GetMembers(memberName ?? "").FirstOrDefault();

            ITypeSymbol? valueType = null;
            if (member is IPropertySymbol property && !property.IsIndexer && !property.IsStatic &&
                property.GetMethod?.DeclaredAccessibility == Accessibility.Public &&
                property.SetMethod?.DeclaredAccessibility == Accessibility.Public && !property.SetMethod.IsInitOnly)
                valueType = property.Type;
            else if (member is IFieldSymbol field && !field.IsStatic && !field.IsReadOnly &&
                !field.IsConst && field.DeclaredAccessibility == Accessibility.Public)
                valueType = field.Type;
            if (valueType == null)
            {
                Reject("the member must be a public readable and writable instance property or mutable field");
                return;
            }
            if (!IsCurveValueType(valueType, compilation))
            {
                Reject("unsupported curve value type '" + valueType.ToDisplayString() +
                    "'; use float, Vector2, Vector3, Vector4, Quaternion or Color");
                return;
            }
            if (!compilation.IsSymbolAccessibleWithin(component, track))
            {
                Reject("the component type is not accessible to the generated track");
                return;
            }
            string componentType = component.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string value = valueType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string name = "@" + track.Name;
            // The declaring type makes inherited bindings share a blend pool. An override
            // keeps its base property's identity; a genuinely hidden member has its own.
            while (member is IPropertySymbol { OverriddenProperty: { } overridden })
                member = overridden;
            string path = member!.ContainingType.ToDisplayString() + "." + member.Name;
            string pathLiteral = SymbolDisplay.FormatLiteral(path, true);
            string diagnostic = SymbolDisplay.FormatLiteral("Animation track '" + track.ToDisplayString() +
                "' targeting '" + target + "' requires TimelineCurveClip<" + valueType.ToDisplayString() + ">", true);
            var source = new StringBuilder("// <auto-generated/>\n#nullable enable\n");
            source.AppendLine("using Acacia.Engine.Animation;");
            if (!track.ContainingNamespace.IsGlobalNamespace)
                source.Append("namespace ").Append(track.ContainingNamespace.ToDisplayString()).AppendLine(" {");
            source.Append(track.DeclaredAccessibility == Accessibility.Public ? "public " : "internal ")
                .Append("partial class ").Append(name)
                .Append(" : global::Acacia.Engine.Timeline.ITrackBinder<").Append(value).AppendLine("> {");
            source.Append("public const string AcaciaTrackTypeName = ").Append(SymbolDisplay.FormatLiteral(typeName, true)).AppendLine(";");
            source.Append("public static global::Acacia.Engine.Timeline.TrackTypeId AcaciaTrackTypeId => new global::Acacia.Engine.Timeline.TrackTypeId(0x")
                .Append(TrackTypeId(typeName).ToString("X8")).AppendLine("u);");
            source.AppendLine("[global::System.Runtime.CompilerServices.ModuleInitializer]");
            source.AppendLine("internal static void AcaciaRegisterTrackType() {");
            source.AppendLine("if (!global::Acacia.Engine.ScriptRuntime.IsInEditorPluginContext)");
            source.Append("global::Acacia.Engine.Timeline.TimelineRegistry.RegisterPropertyTrack<")
                .Append(track.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)).Append(", ").Append(value)
                .AppendLine(">(AcaciaTrackTypeName, AcaciaTrackTypeId); }");
            source.Append("public string PropertyPath => ").Append(pathLiteral).AppendLine(";");
            source.Append("public string? ValidateClip(global::Acacia.Engine.Timeline.TimelineClip clip) => ")
                .Append("clip is global::Acacia.Engine.Timeline.TimelineCurveClip<").Append(value)
                .Append("> ? null : ").Append(diagnostic).AppendLine(";");
            source.AppendLine("public void Evaluate(global::Acacia.Engine.EntityRef entity, global::Acacia.Engine.Timeline.TimelineClip clip, float localTime, float normalizedTime) {");
            source.Append("if (clip is not global::Acacia.Engine.Timeline.TimelineCurveClip<").Append(value)
                .Append("> typed) throw new global::System.ArgumentException(").Append(diagnostic).AppendLine(", nameof(clip));");
            source.AppendLine("Apply(entity, typed.Curve.Sample(localTime)); }");
            source.Append("public void Apply(global::Acacia.Engine.EntityRef entity, ").Append(value).AppendLine(" value) {");
            source.Append("var target = entity.Node?.Require<").Append(componentType)
                .Append(">() ?? throw new global::System.InvalidOperationException(")
                .Append(SymbolDisplay.FormatLiteral("Animation target '" + target + "' requires a live node", true)).AppendLine(");");
            source.AppendLine("Apply(target, value); }");
            source.Append("public void Apply(").Append(componentType).Append(" component, ").Append(value).AppendLine(" value) {");
            source.AppendLine("global::System.ArgumentNullException.ThrowIfNull(component);");
            source.Append("component.@").Append(memberName).AppendLine(" = value; }");
            source.AppendLine("}");
            if (!track.ContainingNamespace.IsGlobalNamespace) source.AppendLine("}");
            output.AddSource(track.ToDisplayString().Replace('.', '_') + ".AnimationProperty.g.cs",
                SourceText.From(source.ToString(), Encoding.UTF8));
        }

        // Stable across builds; the high bit keeps it clear of the built-in ids and of small
        // hand-picked custom ids.
        private static uint TrackTypeId(string typeName) =>
            0x8000_0000u | unchecked((uint)XxHash64.Hash(Encoding.UTF8.GetBytes(typeName)));

        private static string MetadataName(INamedTypeSymbol type)
        {
            string name = type.MetadataName;
            for (var space = type.ContainingNamespace; space is { IsGlobalNamespace: false }; space = space.ContainingNamespace)
                name = space.MetadataName + "." + name;
            return name;
        }

        // Every type here has an AnimationCurveExtensions.Sample overload and a
        // TimelineBlendCoordinator post, so the generated binder samples and blends it.
        private static readonly string[] CurveValueTypes =
        {
            "System.Numerics.Vector2", "System.Numerics.Vector3", "System.Numerics.Vector4",
            "System.Numerics.Quaternion", "Acacia.Engine.Mathematics.Color",
        };

        private static bool IsCurveValueType(ITypeSymbol type, Compilation compilation) =>
            type.SpecialType == SpecialType.System_Single ||
            CurveValueTypes.Any(name =>
                SymbolEqualityComparer.Default.Equals(type, compilation.GetTypeByMetadataName(name)));

        private static bool DerivesFrom(INamedTypeSymbol type, INamedTypeSymbol? expected)
        {
            if (expected == null) return false;
            for (var current = type; current != null; current = current.BaseType)
                if (SymbolEqualityComparer.Default.Equals(current, expected)) return true;
            return false;
        }
    }
}
