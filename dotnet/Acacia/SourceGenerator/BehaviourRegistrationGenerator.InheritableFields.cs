using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Acacia.SourceGenerator
{
    // Weaving turns a serialized field into a blob-backed property of the assembly that declares
    // it. That is the only copy of the value, so the base class and every script deriving from it
    // read the same bytes. Two things follow, and both are emitted here:
    //
    // - An abstract base has no manifest entry of its own, so nothing would weave its fields when
    //   its scripts live in another assembly. EcsFieldManifest.InheritableBasesJson gives the weaver
    //   an entry for it. It is a separate constant because a base never reaches registration,
    //   descriptors or shipped metadata.
    // - A script in another assembly sees a property and no initializer. [AcaciaInheritableField]
    //   tells its generator what the property was: the order of the blob slots and the defaults.
    public partial class BehaviourRegistrationGenerator
    {
        private readonly struct WovenInheritedField
        {
            public IPropertySymbol Property { get; }
            public FieldDefaultInfo Default { get; }

            public WovenInheritedField(IPropertySymbol property, FieldDefaultInfo fieldDefault)
            {
                Property = property;
                Default = fieldDefault;
            }
        }

        private sealed class InheritableFieldDescription
        {
            public string Name { get; }
            public FieldDefaultInfo Default { get; }

            public InheritableFieldDescription(string name, FieldDefaultInfo fieldDefault)
            {
                Name = name;
                Default = fieldDefault;
            }
        }

        private sealed class InheritableScriptInfo
        {
            public string FullyQualifiedName { get; }
            public string CodeQualifiedName { get; }
            public ulong TypeId { get; }

            // Set only for an abstract base, which the generated manifest does not otherwise name.
            public IReadOnlyList<FixedNativeFieldInfo>? BaseEntryFields { get; }
            public IReadOnlyList<InheritableFieldDescription> DeclaredFields { get; }

            public InheritableScriptInfo(
                string fullyQualifiedName,
                string codeQualifiedName,
                ulong typeId,
                IReadOnlyList<FixedNativeFieldInfo>? baseEntryFields,
                IReadOnlyList<InheritableFieldDescription> declaredFields
            )
            {
                FullyQualifiedName = fullyQualifiedName;
                CodeQualifiedName = codeQualifiedName;
                TypeId = typeId;
                BaseEntryFields = baseEntryFields;
                DeclaredFields = declaredFields;
            }
        }

        // A build imports only the public and protected members of a referenced assembly, but a
        // base may weave a private field into a private property that only its attribute names.
        // One member-complete view of a compilation's references, built once per compilation,
        // lets the generator read those properties without the base exposing them.
        private static readonly ConditionalWeakTable<Compilation, Compilation> AllMembersViews = new();

        private static INamedTypeSymbol? FindWithAllMembers(INamedTypeSymbol type, Compilation compilation)
        {
            Compilation view = AllMembersViews.GetValue(compilation, static source =>
                CSharpCompilation.Create(
                    "AcaciaAllMembers",
                    references: source.References,
                    options: new CSharpCompilationOptions(
                        OutputKind.DynamicallyLinkedLibrary,
                        metadataImportOptions: MetadataImportOptions.All
                    )
                )
            );
            foreach (IAssemblySymbol assembly in view.SourceModule.ReferencedAssemblySymbols)
            {
                if (assembly.Identity.Equals(type.ContainingAssembly.Identity))
                    return assembly.GetTypeByMetadataName(MetadataFullName(type));
            }
            return null;
        }

        private static IReadOnlyList<WovenInheritedField> GetWovenInheritedFields(
            INamedTypeSymbol owner,
            Compilation compilation
        )
        {
            // Only metadata carries the woven shape. A base in this compilation still has its field.
            if (owner.DeclaringSyntaxReferences.Length != 0)
                return Array.Empty<WovenInheritedField>();
            INamedTypeSymbol? described = FindWithAllMembers(owner, compilation);
            if (described == null)
                return Array.Empty<WovenInheritedField>();

            var fields = new List<(int Order, WovenInheritedField Field)>();
            foreach (AttributeData attribute in owner.ContainingAssembly.GetAttributes())
            {
                if (
                    !GeneratorTypes.IsEngineType(
                        attribute.AttributeClass,
                        "Acacia.Engine.CompilerServices",
                        "AcaciaInheritableFieldAttribute"
                    )
                )
                    continue;
                ImmutableArray<TypedConstant> arguments = attribute.ConstructorArguments;
                if (!SymbolEqualityComparer.Default.Equals(arguments[0].Value as ISymbol, owner))
                    continue;

                string name = (string)arguments[1].Value!;
                IPropertySymbol? property = described.GetMembers(name).OfType<IPropertySymbol>().FirstOrDefault();
                if (property == null)
                    continue;
                fields.Add(
                    (
                        (int)arguments[2].Value!,
                        new WovenInheritedField(
                            property,
                            new FieldDefaultInfo(
                                (bool)arguments[3].Value!,
                                (string)arguments[4].Value!,
                                (string?)arguments[5].Value
                            )
                        )
                    )
                );
            }
            return fields.OrderBy(field => field.Order).Select(field => field.Field).ToList();
        }

        /// <summary>
        /// The fields that bases of <paramref name="symbol"/> in another assembly wove into
        /// properties, grouped by declaring type from derived to base, or from base to derived when
        /// <paramref name="baseFirst"/> is set. A woven field whose name a more-derived instance
        /// field takes is dropped, as <see cref="OwnerSerializedFields"/> drops a hidden field.
        /// </summary>
        private static List<WovenInheritedField> OwnerWovenInheritedFields(
            INamedTypeSymbol symbol,
            Compilation compilation,
            bool baseFirst = false
        )
        {
            var declaringTypes = new List<List<WovenInheritedField>>();
            var names = new HashSet<string>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol current in SerializableOwnerHierarchy(symbol))
            {
                var woven = new List<WovenInheritedField>();
                foreach (WovenInheritedField field in GetWovenInheritedFields(current, compilation))
                {
                    if (names.Add(field.Property.Name))
                        woven.Add(field);
                }
                declaringTypes.Add(woven);
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is IFieldSymbol { IsStatic: false } field)
                        names.Add(field.Name);
                }
            }
            if (baseFirst)
                declaringTypes.Reverse();
            return declaringTypes.SelectMany(fields => fields).ToList();
        }

        private static IPropertySymbol? GetWrittenWovenInheritedField(IOperation operation, Compilation compilation)
        {
            if (
                GetWriteTarget(operation) is not IPropertyReferenceOperation reference
                || reference.Instance == null
                || UnwrapDefaultOperation(reference.Instance) is not IInstanceReferenceOperation
            )
            {
                return null;
            }
            return GetWovenInheritedFields(reference.Property.ContainingType, compilation)
                .Any(field => field.Property.Name == reference.Property.Name)
                ? reference.Property
                : null;
        }

        private static InheritableScriptInfo? GetInheritableScriptInfo(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax classDecl = (ClassDeclarationSyntax)ctx.Node;
            if (
                ctx.SemanticModel.GetDeclaredSymbol(classDecl) is not INamedTypeSymbol symbol
                || symbol.IsSealed
                || symbol.DeclaredAccessibility != Accessibility.Public
                || !GeneratorTypes.InheritsFrom(symbol, BehaviourName)
                || IsUnsupportedScriptShape(symbol)
            )
            {
                return null;
            }

            Compilation compilation = ctx.SemanticModel.Compilation;
            var referenceBuilder = new ReferenceModelBuilder(compilation);
            List<FixedNativeFieldInfo> fixedFields = CollectFixedNativeFields(
                symbol,
                compilation,
                referenceBuilder,
                woven: true
            );

            // An abstract base is woven only if all of its state fits the blob prefix. Otherwise its
            // fields stay as they are, and a script inheriting them across assemblies is refused.
            if (
                symbol.IsAbstract
                && (
                    fixedFields.Count == 0
                    || !fixedFields.All(IsDirectValueField)
                    || CollectDynamicFields(symbol, compilation, referenceBuilder, woven: true).Count != 0
                    || CollectAggregateFields(symbol, compilation, referenceBuilder, woven: true).Count != 0
                )
            )
            {
                return null;
            }

            var declaredFields = new List<InheritableFieldDescription>();
            foreach (IFieldSymbol field in symbol.GetMembers().OfType<IFieldSymbol>())
            {
                if (fixedFields.Any(candidate => IsDirectValueField(candidate) && candidate.Name == field.Name))
                {
                    declaredFields.Add(
                        new InheritableFieldDescription(field.Name, GetFieldDefaultInfo(field, compilation))
                    );
                }
            }

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = symbol.CanonicalName();
            return new InheritableScriptInfo(
                fullyQualifiedName,
                codeQualifiedName,
                GeneratorTypes.TypeId(fullyQualifiedName),
                symbol.IsAbstract ? fixedFields : null,
                declaredFields
            );
        }

        private static bool IsDirectValueField(FixedNativeFieldInfo field)
        {
            return field.MemberPath.Count == 1 && field.ReferenceContract == null;
        }

        private static string? BuildInheritableFields(ImmutableArray<InheritableScriptInfo?> found)
        {
            // A partial class reaches the provider once per declaration.
            InheritableScriptInfo[] scripts = found
                .Where(script => script != null)
                .Select(script => script!)
                .GroupBy(script => script.FullyQualifiedName, StringComparer.Ordinal)
                .Select(group => group.First())
                .OrderBy(script => script.FullyQualifiedName, StringComparer.Ordinal)
                .ToArray();
            InheritableScriptInfo[] bases = scripts.Where(script => script.BaseEntryFields != null).ToArray();
            if (bases.Length == 0 && scripts.All(script => script.DeclaredFields.Count == 0))
                return null;

            var sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine();
            foreach (InheritableScriptInfo script in scripts)
            {
                for (int order = 0; order < script.DeclaredFields.Count; order++)
                {
                    InheritableFieldDescription field = script.DeclaredFields[order];
                    string descriptorDefault = GeneratorStrings.Quote(field.Default.DescriptorDefaultValueJson);
                    sb.Append("[assembly: global::Acacia.Engine.CompilerServices.AcaciaInheritableField(typeof(")
                        .Append(script.CodeQualifiedName)
                        .Append("), ")
                        .Append(GeneratorStrings.Quote(field.Name))
                        .Append(", ")
                        .Append(order.ToString(CultureInfo.InvariantCulture))
                        .Append(", ")
                        .Append(field.Default.HasInitializer ? "true" : "false")
                        .Append(", ")
                        .Append(GeneratorStrings.Quote(field.Default.DefaultValueJson))
                        .Append(", ")
                        .Append(descriptorDefault)
                        .AppendLine(")]");
                }
            }
            if (bases.Length != 0)
            {
                sb.AppendLine();
                sb.AppendLine("namespace Acacia.Generated");
                sb.AppendLine("{");
                sb.AppendLine("    internal static partial class EcsFieldManifest");
                sb.AppendLine("    {");
                sb.AppendLine(
                    "        internal const string InheritableBasesJson = "
                        + $"{GeneratorStrings.Quote(BuildInheritableBasesJson(bases))};"
                );
                sb.AppendLine("    }");
                sb.AppendLine("}");
            }
            return sb.ToString();
        }

        private static string BuildInheritableBasesJson(IReadOnlyList<InheritableScriptInfo> bases)
        {
            var sb = new StringBuilder();
            sb.Append("{\"schemaVersion\":");
            sb.Append(ManifestSchema);
            sb.Append(",\"referenceTypes\":[],\"types\":[");
            for (int i = 0; i < bases.Count; i++)
            {
                if (i > 0)
                    sb.Append(',');
                AppendEcsTypeManifestJson(
                    sb,
                    bases[i].FullyQualifiedName,
                    bases[i].TypeId,
                    bases[i].BaseEntryFields!,
                    Array.Empty<SerializableFieldInfo>(),
                    Array.Empty<AggregateFieldInfo>(),
                    factoryEligible: null
                );
            }
            sb.Append("]}");
            return sb.ToString();
        }
    }
}
