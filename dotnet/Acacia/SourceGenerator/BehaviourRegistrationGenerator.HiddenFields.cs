using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static readonly DiagnosticDescriptor HiddenSerializedFieldRule = new DiagnosticDescriptor(
            id: "ACACIA017",
            title: "Serialized field is hidden by a non-serialized field",
            messageFormat: "Script '{0}' cannot serialize field '{1}' declared on '{2}': non-serialized field '{1}' on '{3}' hides it, and Acacia binds serialized script fields by name; rename one of them",
            category: "Acacia.Usage",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static void RegisterHiddenSerializedFieldDiagnostics(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<HiddenSerializedFieldViolation?> provider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetHiddenSerializedFieldViolation(ctx))
                .Where(static violation => violation != null);

            context.RegisterSourceOutput(provider, static (spc, violation) =>
            {
                foreach (HiddenSerializedFieldSite site in violation!.Sites)
                {
                    spc.ReportDiagnostic(Diagnostic.Create(
                        HiddenSerializedFieldRule,
                        violation.Location,
                        violation.ClassName,
                        site.FieldName,
                        site.DeclaringType,
                        site.HidingType));
                }
            });
        }

        /// <summary>
        /// A serialized field that a more-derived non-serialized field of the same name hides.
        /// <see cref="OwnerSerializedFields"/> drops it, because the generated accessors and the
        /// weaver would bind the name to the hiding field; this reports the loss instead.
        /// </summary>
        private static HiddenSerializedFieldViolation? GetHiddenSerializedFieldViolation(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol ||
                symbol.IsAbstract ||
                !GeneratorTypes.InheritsFrom(symbol, BehaviourName) ||
                IsUnsupportedScriptShape(symbol))
            {
                return null;
            }

            IAssemblySymbol consumer = ctx.SemanticModel.Compilation.Assembly;
            var sites = new List<HiddenSerializedFieldSite>();
            foreach (IFieldSymbol field in GeneratorFields.Collect(symbol, consumer, IsOwnerHierarchyRoot))
            {
                if (!IsReachableFromOwner(symbol, field) ||
                    GeneratorFields.FindHidingField(symbol, field) is not IFieldSymbol hiding)
                {
                    continue;
                }
                sites.Add(new HiddenSerializedFieldSite(
                    field.Name,
                    field.ContainingType.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                    hiding.ContainingType.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat)));
            }

            return sites.Count == 0
                ? null
                : new HiddenSerializedFieldViolation(
                    symbol.ToDisplayString(SymbolDisplayFormat.CSharpErrorMessageFormat),
                    sites,
                    classDecl.Identifier.GetLocation());
        }
    }

    internal sealed class HiddenSerializedFieldSite : IEquatable<HiddenSerializedFieldSite>
    {
        public string FieldName { get; }
        public string DeclaringType { get; }
        public string HidingType { get; }

        public HiddenSerializedFieldSite(string fieldName, string declaringType, string hidingType)
        {
            FieldName = fieldName;
            DeclaringType = declaringType;
            HidingType = hidingType;
        }

        public bool Equals(HiddenSerializedFieldSite? other) =>
            other is not null &&
            FieldName == other.FieldName &&
            DeclaringType == other.DeclaringType &&
            HidingType == other.HidingType;

        public override bool Equals(object? obj) => Equals(obj as HiddenSerializedFieldSite);

        public override int GetHashCode() =>
            (FieldName.GetHashCode() * 31 + DeclaringType.GetHashCode()) * 31 + HidingType.GetHashCode();
    }

    internal sealed class HiddenSerializedFieldViolation : IEquatable<HiddenSerializedFieldViolation>
    {
        public string ClassName { get; }
        public IReadOnlyList<HiddenSerializedFieldSite> Sites { get; }
        public Location Location { get; }

        public HiddenSerializedFieldViolation(string className, IReadOnlyList<HiddenSerializedFieldSite> sites, Location location)
        {
            ClassName = className;
            Sites = sites;
            Location = location;
        }

        public bool Equals(HiddenSerializedFieldViolation? other) =>
            other is not null &&
            ClassName == other.ClassName &&
            Location.Equals(other.Location) &&
            Sites.SequenceEqual(other.Sites);

        public override bool Equals(object? obj) => Equals(obj as HiddenSerializedFieldViolation);

        public override int GetHashCode() => ClassName.GetHashCode();
    }
}
