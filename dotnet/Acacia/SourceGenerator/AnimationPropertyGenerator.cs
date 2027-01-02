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
            "ACACIA901",
            "Invalid animation property binding",
            "Animation track '{0}' cannot target '{1}': {2}",
            "Acacia.Animation",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            var bindings = context.SyntaxProvider.ForAttributeWithMetadataName(
                "Acacia.Engine.Timeline.AnimationPropertyAttribute",
                static (node, _) => node is ClassDeclarationSyntax,
                static (syntax, _) => syntax
            );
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
            void Reject(string reason) =>
                output.ReportDiagnostic(
                    Diagnostic.Create(
                        InvalidBinding,
                        context.TargetNode.GetLocation(),
                        track.ToDisplayString(),
                        target,
                        reason
                    )
                );

            if (
                track.IsStatic
                || track.IsAbstract
                || track.Arity != 0
                || track.ContainingType != null
                || track.BaseType?.SpecialType != SpecialType.System_Object
                || track.DeclaringSyntaxReferences.Any(reference =>
                    reference.GetSyntax() is not ClassDeclarationSyntax declaration
                    || !declaration.Modifiers.Any(SyntaxKind.PartialKeyword)
                )
            )
            {
                Reject("declare a non-abstract, non-generic, top-level partial class without a base class");
                return;
            }
            if (
                !track.InstanceConstructors.Any(constructor =>
                    constructor.Parameters.IsEmpty && constructor.DeclaredAccessibility == Accessibility.Public
                )
            )
            {
                Reject("the track class needs a public parameterless constructor");
                return;
            }
            var compilation = context.SemanticModel.Compilation;
            // A timeline names the track by this, like Type.FullName names the class at run time.
            string typeName = MetadataName(track);
            var builtInTypes = compilation.GetTypeByMetadataName("Acacia.Engine.Timeline.BuiltinTrackTypeId");
            if (
                builtInTypes != null
                && builtInTypes.GetMembers(typeName).Any(field => field is IFieldSymbol { HasConstantValue: true })
            )
            {
                Reject("its type name '" + typeName + "' is a built-in timeline track type name");
                return;
            }
            if (
                component == null
                || component.IsUnboundGenericType
                || !DerivesFrom(component, compilation.GetTypeByMetadataName("Acacia.Engine.Component"))
            )
            {
                Reject("the target type must derive from Acacia.Engine.Component");
                return;
            }
            ISymbol? member = null;
            for (var current = component; current != null && member == null; current = current.BaseType)
                member = current.GetMembers(memberName ?? "").FirstOrDefault();

            ITypeSymbol? valueType = null;
            if (
                member is IPropertySymbol property
                && !property.IsIndexer
                && !property.IsStatic
                && property.GetMethod?.DeclaredAccessibility == Accessibility.Public
                && property.SetMethod?.DeclaredAccessibility == Accessibility.Public
                && !property.SetMethod.IsInitOnly
            )
                valueType = property.Type;
            else if (
                member is IFieldSymbol field
                && !field.IsStatic
                && !field.IsReadOnly
                && !field.IsConst
                && field.DeclaredAccessibility == Accessibility.Public
            )
                valueType = field.Type;
            if (valueType == null)
            {
                Reject("the member must be a public readable and writable instance property or mutable field");
                return;
            }
            if (ValueSupport(valueType, compilation) is not { } support)
            {
                Reject(
                    "unsupported curve value type '"
                        + valueType.ToDisplayString()
                        + "'; use float, Vector2, Vector3, Vector4, Quaternion, Color, bool, int, an enum or "
                        + "AssetRef<T>"
                );
                return;
            }
            if (
                valueType.TypeKind == TypeKind.Enum
                && valueType
                    .GetMembers()
                    .FirstOrDefault(enumMember =>
                        enumMember is IFieldSymbol { HasConstantValue: true } && ReadsAsAssetReference(enumMember.Name)
                    )
                    is { } clash
            )
            {
                Reject(
                    "enum member '"
                        + clash.ToDisplayString()
                        + "' reads as an asset reference and cannot be a timeline key"
                );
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
            string diagnostic = SymbolDisplay.FormatLiteral(
                "Animation track '"
                    + track.ToDisplayString()
                    + "' targeting '"
                    + target
                    + "' requires TimelineCurveClip<"
                    + valueType.ToDisplayString()
                    + ">",
                true
            );
            var source = new StringBuilder("// <auto-generated/>\n#nullable enable\n");
            source.AppendLine("using Acacia.Engine;");
            source.AppendLine("using Acacia.Engine.Curves;");
            if (!track.ContainingNamespace.IsGlobalNamespace)
                source.Append("namespace ").Append(track.ContainingNamespace.ToDisplayString()).AppendLine(" {");
            source
                .Append(track.DeclaredAccessibility == Accessibility.Public ? "public " : "internal ")
                .Append("partial class ")
                .Append(name)
                .Append(" : global::Acacia.Engine.CompilerServices.ITrackBinder<")
                .Append(value)
                .AppendLine(">, global::Acacia.Engine.CompilerServices.ITimelineCheckpointBinder {");
            source.AppendLine(
                "    public global::Acacia.Engine.CompilerServices.ITimelineTrackCheckpoint CaptureCheckpoint("
                    + "global::Acacia.Engine.CompilerServices.TimelineEvaluationContext context) => "
                    + "global::Acacia.Engine.CompilerServices.TimelineTrackCheckpoint.Stateless;"
            );
            source
                .Append("public const string AcaciaTrackTypeName = ")
                .Append(SymbolDisplay.FormatLiteral(typeName, true))
                .AppendLine(";");
            source
                .Append(
                    "public static global::Acacia.Engine.Timeline.TrackTypeId AcaciaTrackTypeId => new global::Acacia."
                        + "Engine.Timeline.TrackTypeId(0x"
                )
                .Append(TrackTypeId(typeName).ToString("X8"))
                .AppendLine("u);");
            source.AppendLine("[global::System.Runtime.CompilerServices.ModuleInitializer]");
            source.AppendLine("internal static void AcaciaRegisterTrackType() {");
            source.AppendLine("if (!global::Acacia.Engine.CompilerServices.ScriptRuntime.IsInEditorPluginContext)");
            source
                .Append("global::Acacia.Engine.Timeline.TimelineRegistry.RegisterPropertyTrack<")
                .Append(track.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat))
                .Append(", ")
                .Append(value)
                .Append(">(AcaciaTrackTypeName, AcaciaTrackTypeId")
                .Append(support.Reader)
                .AppendLine("); }");
            source.Append("public string PropertyPath => ").Append(pathLiteral).AppendLine(";");
            source
                .Append("public string? ValidateClip(global::Acacia.Engine.Timeline.TimelineClip clip) => ")
                .Append("clip is global::Acacia.Engine.Timeline.TimelineCurveClip<")
                .Append(value)
                .Append("> ? null : ")
                .Append(diagnostic)
                .AppendLine(";");
            source.AppendLine(
                "public void Evaluate(global::Acacia.Engine.Entity entity, global::Acacia.Engine.Timeline."
                    + "TimelineClip clip, float localTime, float normalizedTime) {"
            );
            source
                .Append("if (clip is not global::Acacia.Engine.Timeline.TimelineCurveClip<")
                .Append(value)
                .Append("> typed) throw new global::System.ArgumentException(")
                .Append(diagnostic)
                .AppendLine(", nameof(clip));");
            source.Append("Apply(entity, typed.Curve.").Append(support.Sample).AppendLine("(localTime)); }");
            source
                .Append("public void Apply(global::Acacia.Engine.Entity entity, ")
                .Append(value)
                .AppendLine(" value) {");
            source
                .Append("var target = entity.Node?.Require<")
                .Append(componentType)
                .Append(">() ?? throw new global::System.InvalidOperationException(")
                .Append(SymbolDisplay.FormatLiteral("Animation target '" + target + "' requires a live node", true))
                .AppendLine(");");
            source.AppendLine("Apply(target, value); }");
            source
                .Append("public void Apply(")
                .Append(componentType)
                .Append(" component, ")
                .Append(value)
                .AppendLine(" value) {");
            source.AppendLine("global::System.ArgumentNullException.ThrowIfNull(component);");
            source.Append("component.@").Append(memberName).AppendLine(" = value; }");
            source
                .Append("public bool TryRead(global::Acacia.Engine.Entity entity, out ")
                .Append(value)
                .AppendLine(" value) {");
            source
                .Append("if (entity.Node?.Get<")
                .Append(componentType)
                .Append(">() is { } target) { value = target.@")
                .Append(memberName)
                .AppendLine("; return true; }");
            source.AppendLine("value = default; return false; }");
            source.AppendLine("}");
            if (!track.ContainingNamespace.IsGlobalNamespace)
                source.AppendLine("}");
            output.AddSource(
                track.ToDisplayString().Replace('.', '_') + ".AnimationProperty.g.cs",
                SourceText.From(source.ToString(), Encoding.UTF8)
            );
        }

        // Stable across builds; the high bit keeps it clear of the built-in ids and of small
        // hand-picked custom ids.
        private static uint TrackTypeId(string typeName) =>
            0x8000_0000u | unchecked((uint)XxHash64.Hash(Encoding.UTF8.GetBytes(typeName)));

        private static string MetadataName(INamedTypeSymbol type)
        {
            string name = type.MetadataName;
            for (
                var space = type.ContainingNamespace;
                space is { IsGlobalNamespace: false };
                space = space.ContainingNamespace
            )
                name = space.MetadataName + "." + name;
            return name;
        }

        // Every type here has an AnimationCurveExtensions.Sample overload and a
        // TimelineBlendCoordinator post, so the generated binder samples and blends it.
        private static readonly string[] CurveValueTypes =
        {
            "System.Numerics.Vector2",
            "System.Numerics.Vector3",
            "System.Numerics.Vector4",
            "System.Numerics.Quaternion",
            "Acacia.Engine.Mathematics.Color",
        };

        // The curve method a generated binder samples a supported value type with, and the key
        // reader argument its registration passes; null for a type a property track cannot key.
        // Discrete values (bool, int, enums, asset references) step and are never blended.
        private static (string Sample, string Reader)? ValueSupport(ITypeSymbol type, Compilation compilation)
        {
            if (
                type.SpecialType == SpecialType.System_Single
                || CurveValueTypes.Any(name =>
                    SymbolEqualityComparer.Default.Equals(type, compilation.GetTypeByMetadataName(name))
                )
            )
                return ("Sample", "");
            if (type.SpecialType is SpecialType.System_Boolean or SpecialType.System_Int32)
                return ("SampleStep", "");
            const string keyReader = ", global::Acacia.Engine.CompilerServices.TimelineKeyReader.";
            if (type.TypeKind == TypeKind.Enum)
                return (
                    "SampleStep",
                    keyReader + "ForEnum<" + type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat) + ">()"
                );
            if (
                type is INamedTypeSymbol { TypeArguments: { Length: 1 } arguments } named
                && SymbolEqualityComparer.Default.Equals(
                    named.OriginalDefinition,
                    compilation.GetTypeByMetadataName("Acacia.Engine.AssetRef`1")
                )
            )
                return (
                    "SampleStep",
                    keyReader
                        + "ForAsset<"
                        + arguments[0].ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                        + ">()"
                );
            return null;
        }

        // In a property track's keys only asset references may be strings that parse as an
        // asset id (a GUID) or contain "://", so an enum member name must not look like one.
        private static bool ReadsAsAssetReference(string name) => Guid.TryParse(name, out _) || name.Contains("://");

        private static bool DerivesFrom(INamedTypeSymbol type, INamedTypeSymbol? expected)
        {
            if (expected == null)
                return false;
            for (var current = type; current != null; current = current.BaseType)
                if (SymbolEqualityComparer.Default.Equals(current, expected))
                    return true;
            return false;
        }
    }
}
