using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.IO;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.Analyzers
{
    [DiagnosticAnalyzer(LanguageNames.CSharp)]
    public sealed partial class TwinCheckAnalyzer : DiagnosticAnalyzer
    {
        private const string RustApiFileName = "rust-public-api.tsv";

        private static readonly HashSet<string> ScriptFacingAssemblies = new HashSet<string>(
            new[] { "Acacia.Engine", "Acacia.Editor", "Acacia.Testing" },
            StringComparer.Ordinal);

        private static readonly HashSet<string> LanguageObjectMethods = new HashSet<string>(
            new[]
            {
                "Equals",
                "GetHashCode",
                "ToString",
                "CompareTo",
                "Dispose",
                "DisposeAsync",
                "GetEnumerator",
                "Deconstruct",
                "PrintMembers",
                "<Clone>$",
            },
            StringComparer.Ordinal);

        private static readonly HashSet<string> LanguageObjectProperties = new HashSet<string>(
            new[] { "EqualityContract" },
            StringComparer.Ordinal);

        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(
                DiagnosticDescriptors.MissingRustTwin,
                DiagnosticDescriptors.MissingCSharpTwin,
                DiagnosticDescriptors.TwinSeedMatch);

        public override void Initialize(AnalysisContext context)
        {
            context.ConfigureGeneratedCodeAnalysis(GeneratedCodeAnalysisFlags.None);
            context.EnableConcurrentExecution();
            context.RegisterCompilationAction(AnalyzeCompilation);
        }

        private static void AnalyzeCompilation(CompilationAnalysisContext context)
        {
            Compilation compilation = context.Compilation;
            string? assemblyName = compilation.AssemblyName;
            if (string.IsNullOrEmpty(assemblyName) || !ScriptFacingAssemblies.Contains(assemblyName!))
            {
                return;
            }

            AdditionalText? apiFile = context.Options.AdditionalFiles.FirstOrDefault(file =>
                string.Equals(Path.GetFileName(file.Path), RustApiFileName, StringComparison.OrdinalIgnoreCase));
            if (apiFile == null)
            {
                return;
            }

            SourceText? text = apiFile.GetText(context.CancellationToken);
            if (text == null)
            {
                return;
            }

            RustApiCatalog catalog = RustApiCatalog.ParseForAssembly(text.ToString(), assemblyName!);
            bool emitSeed = context.Options.AnalyzerConfigOptionsProvider.GlobalOptions.TryGetValue(
                "build_property.AcaciaEmitTwinSeed",
                out string? emitSeedRaw)
                && string.Equals(emitSeedRaw, "true", StringComparison.OrdinalIgnoreCase);
            var seedMatches = emitSeed ? new HashSet<string>(StringComparer.Ordinal) : null;
            var matchedFreeItemTwins = emitSeed ? new Dictionary<RustApiCatalog.RustMember, string>() : null;
            INamedTypeSymbol? assetBaseType = compilation.GetTypeByMetadataName("Acacia.Engine.Asset");
            INamedTypeSymbol? exceptionBaseType = compilation.GetTypeByMetadataName("System.Exception");
            INamedTypeSymbol? attributeBaseType = compilation.GetTypeByMetadataName("System.Attribute");

            var publicTypes = new List<INamedTypeSymbol>();
            CollectPublicTypes(compilation.Assembly.GlobalNamespace, publicTypes);

            var typesByName = new Dictionary<string, List<INamedTypeSymbol>>(StringComparer.Ordinal);
            foreach (INamedTypeSymbol type in publicTypes)
            {
                if (NameConventions.IsExcludedInteropTypeName(type.Name))
                {
                    continue;
                }

                if (!typesByName.TryGetValue(type.Name, out List<INamedTypeSymbol>? list))
                {
                    list = new List<INamedTypeSymbol>();
                    typesByName[type.Name] = list;
                }

                list.Add(type);
            }

            // Detect C# data-enum representations:
            // 1. readonly struct E + public enum EKind
            // 2. abstract record E + sealed record subtypes V : E
            var kindEnumOwners = new Dictionary<INamedTypeSymbol, INamedTypeSymbol>(SymbolEqualityComparer.Default);
            var recordVariantOwners = new Dictionary<INamedTypeSymbol, INamedTypeSymbol>(
                SymbolEqualityComparer.Default);
            var recordVariantsByOwner = new Dictionary<INamedTypeSymbol, List<INamedTypeSymbol>>(
                SymbolEqualityComparer.Default);

            foreach (INamedTypeSymbol type in publicTypes)
            {
                if (type.TypeKind == TypeKind.Enum && type.Name.EndsWith("Kind", StringComparison.Ordinal))
                {
                    string ownerName = type.Name.Substring(0, type.Name.Length - "Kind".Length);
                    if (catalog.TypesByName.TryGetValue(ownerName, out RustApiCatalog.RustTypeInfo? rustInfo)
                        && rustInfo.EffectiveKind == "data_enum"
                        && typesByName.TryGetValue(ownerName, out List<INamedTypeSymbol>? owners))
                    {
                        INamedTypeSymbol? readonlyStruct = owners.FirstOrDefault(
                            o => o.TypeKind == TypeKind.Struct && o.IsReadOnly);
                        if (readonlyStruct != null)
                        {
                            kindEnumOwners[type] = readonlyStruct;
                        }
                    }
                }

                if (type.IsRecord && type.IsSealed && type.BaseType != null
                    && type.BaseType.IsRecord && type.BaseType.IsAbstract)
                {
                    INamedTypeSymbol owner = type.BaseType;
                    if (catalog.TypesByName.TryGetValue(owner.Name, out RustApiCatalog.RustTypeInfo? rustInfo)
                        && rustInfo.EffectiveKind == "data_enum")
                    {
                        recordVariantOwners[type] = owner;
                        if (!recordVariantsByOwner.TryGetValue(owner, out List<INamedTypeSymbol>? variants))
                        {
                            variants = new List<INamedTypeSymbol>();
                            recordVariantsByOwner[owner] = variants;
                        }

                        variants.Add(type);
                    }
                }
            }

            var matchedRustTypes = new HashSet<string>(StringComparer.Ordinal);
            var rustMatchedMembers = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);
            var rustMatchedVariants = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);
            var matchedFreeItems = new HashSet<RustApiCatalog.RustMember>();
            var matchedAttributes = new HashSet<string>(StringComparer.Ordinal);

            foreach (INamedTypeSymbol csType in publicTypes)
            {
                if (NameConventions.IsExcludedInteropTypeName(csType.Name))
                {
                    continue;
                }

                // Handled through its owning data_enum type.
                if (kindEnumOwners.TryGetValue(csType, out INamedTypeSymbol? structOwner))
                {
                    RustApiCatalog.RustTypeInfo rustEnum = catalog.TypesByName[structOwner.Name];
                    MatchKindEnumVariants(context, csType, rustEnum, rustMatchedVariants);
                    continue;
                }

                if (recordVariantOwners.TryGetValue(csType, out INamedTypeSymbol? recordOwner))
                {
                    RustApiCatalog.RustTypeInfo rustEnum = catalog.TypesByName[recordOwner.Name];
                    MatchRecordVariantType(context, csType, rustEnum, rustMatchedVariants);
                    continue;
                }

                // C# <X>Attribute <-> Rust helper attribute `x`.
                if (attributeBaseType != null
                    && DerivesFrom(csType, attributeBaseType)
                    && csType.Name.EndsWith("Attribute", StringComparison.Ordinal)
                    && csType.Name.Length > "Attribute".Length)
                {
                    string subject = csType.Name.Substring(0, csType.Name.Length - "Attribute".Length);
                    string normAttr = NameConventions.NormalizeIdentifierWords(subject);
                    if (catalog.AttributesByNormalized.TryGetValue(normAttr, out RustApiCatalog.RustMember? attr))
                    {
                        matchedAttributes.Add(normAttr);
                        RecordSeedMatch(
                            seedMatches,
                            attr.CrateName,
                            assemblyName!,
                            "attribute",
                            attr.Name,
                            csType.Name);
                        continue;
                    }
                }

                RustApiCatalog.RustTypeInfo? rustType = FindRustTwinType(
                    csType,
                    assetBaseType,
                    exceptionBaseType,
                    catalog);

                List<RustApiCatalog.RustMember>? moduleFreeItems = null;
                if (csType.IsStatic)
                {
                    string normClass = NameConventions.NormalizeIdentifierWords(csType.Name);
                    catalog.FreeItemsByModuleHome.TryGetValue(normClass, out moduleFreeItems);
                }

                // Static class named after a Rust module or crate domain.
                if (rustType == null && moduleFreeItems != null && moduleFreeItems.Count > 0)
                {
                    MatchStaticModuleMembers(
                        context,
                        compilation,
                        csType,
                        moduleFreeItems,
                        matchedFreeItems,
                        matchedFreeItemTwins);
                    continue;
                }

                if (rustType == null)
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(csType),
                        TypeKindLabel(csType),
                        csType.Name));
                    continue;
                }

                matchedRustTypes.Add(rustType.Name);
                RecordSeedMatch(
                    seedMatches,
                    rustType.CrateName,
                    assemblyName!,
                    rustType.Kind,
                    rustType.Name,
                    csType.Name);
                if (!rustMatchedMembers.TryGetValue(rustType.Name, out HashSet<string>? matchedMembers))
                {
                    matchedMembers = new HashSet<string>(StringComparer.Ordinal);
                    rustMatchedMembers[rustType.Name] = matchedMembers;
                }

                if (!rustMatchedVariants.TryGetValue(rustType.Name, out HashSet<string>? matchedVariants))
                {
                    matchedVariants = new HashSet<string>(StringComparer.Ordinal);
                    rustMatchedVariants[rustType.Name] = matchedVariants;
                }

                bool hasKindEnum = kindEnumOwners.Values.Any(
                    owner => SymbolEqualityComparer.Default.Equals(owner, csType));
                bool hasRecordVariants = recordVariantsByOwner.ContainsKey(csType);

                MatchTypeMembers(
                    context,
                    compilation,
                    csType,
                    rustType,
                    moduleFreeItems,
                    hasKindEnum,
                    hasRecordVariants,
                    matchedMembers,
                    matchedVariants,
                    matchedFreeItems,
                    matchedFreeItemTwins);
            }

            if (seedMatches != null && matchedFreeItemTwins != null)
            {
                foreach (KeyValuePair<RustApiCatalog.RustMember, string> kvp in matchedFreeItemTwins)
                {
                    RustApiCatalog.RustMember item = kvp.Key;
                    RecordSeedMatch(seedMatches, item.CrateName, assemblyName!, item.Kind, item.Name, kvp.Value);
                }

                foreach (string row in seedMatches)
                {
                    string[] cols = row.Split('\t');
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.TwinSeedMatch,
                        Location.None,
                        cols[0],
                        cols[1],
                        cols[2],
                        cols[3],
                        cols[4]));
                }
            }

            // Direction 2: Rust -> C# mismatches
            foreach (KeyValuePair<string, RustApiCatalog.RustTypeInfo> kvp in catalog.TypesByName)
            {
                RustApiCatalog.RustTypeInfo rustType = kvp.Value;
                if (NameConventions.IsExcludedInteropTypeName(rustType.Name))
                {
                    continue;
                }

                if (!matchedRustTypes.Contains(rustType.Name))
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingCSharpTwin,
                        Location.None,
                        rustType.Kind,
                        rustType.Name,
                        rustType.CrateName,
                        assemblyName!));
                    continue;
                }

                HashSet<string> matchedMembers = rustMatchedMembers.TryGetValue(rustType.Name, out HashSet<string>? mm)
                    ? mm
                    : new HashSet<string>(StringComparer.Ordinal);
                HashSet<string> matchedVariants =
                    rustMatchedVariants.TryGetValue(rustType.Name, out HashSet<string>? mv)
                        ? mv
                        : new HashSet<string>(StringComparer.Ordinal);

                foreach (RustApiCatalog.RustMember variant in rustType.Variants)
                {
                    if (!matchedVariants.Contains(variant.Name))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingCSharpTwin,
                            Location.None,
                            "variant",
                            rustType.Name + "::" + variant.Name,
                            variant.CrateName,
                            assemblyName!));
                    }
                }

                foreach (RustApiCatalog.RustMember member in rustType.Members)
                {
                    if (!matchedMembers.Contains(member.Name))
                    {
                        string kindLabel = member.IsTraitMethod ? "trait method" : member.Kind;
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingCSharpTwin,
                            Location.None,
                            kindLabel,
                            rustType.Name + "::" + member.Name,
                            member.CrateName,
                            assemblyName!));
                    }
                }
            }

            foreach (RustApiCatalog.RustMember freeItem in catalog.FreeItems)
            {
                if (matchedFreeItems.Contains(freeItem))
                {
                    continue;
                }

                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.MissingCSharpTwin,
                    Location.None,
                    freeItem.Kind,
                    freeItem.Name,
                    freeItem.CrateName,
                    assemblyName!));
            }

            foreach (KeyValuePair<string, RustApiCatalog.RustMember> kvp in catalog.AttributesByNormalized)
            {
                if (matchedAttributes.Contains(kvp.Key))
                {
                    continue;
                }

                RustApiCatalog.RustMember attr = kvp.Value;
                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.MissingCSharpTwin,
                    Location.None,
                    "attribute",
                    attr.Name,
                    attr.CrateName,
                    assemblyName!));
            }
        }

        private static void MatchKindEnumVariants(
            CompilationAnalysisContext context,
            INamedTypeSymbol kindEnum,
            RustApiCatalog.RustTypeInfo rustEnum,
            Dictionary<string, HashSet<string>> rustMatchedVariants)
        {
            if (!rustMatchedVariants.TryGetValue(rustEnum.Name, out HashSet<string>? matched))
            {
                matched = new HashSet<string>(StringComparer.Ordinal);
                rustMatchedVariants[rustEnum.Name] = matched;
            }

            foreach (IFieldSymbol member in kindEnum.GetMembers().OfType<IFieldSymbol>())
            {
                if (member.IsImplicitlyDeclared || member.DeclaredAccessibility != Accessibility.Public)
                {
                    continue;
                }

                RustApiCatalog.RustMember? rustVariant = rustEnum.Variants.FirstOrDefault(
                    v => string.Equals(v.Name, member.Name, StringComparison.Ordinal));
                if (rustVariant != null)
                {
                    matched.Add(rustVariant.Name);
                }
                else
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(member),
                        "enum member",
                        kindEnum.Name + "." + member.Name));
                }
            }
        }

        private static void MatchRecordVariantType(
            CompilationAnalysisContext context,
            INamedTypeSymbol variantRecord,
            RustApiCatalog.RustTypeInfo rustEnum,
            Dictionary<string, HashSet<string>> rustMatchedVariants)
        {
            if (!rustMatchedVariants.TryGetValue(rustEnum.Name, out HashSet<string>? matched))
            {
                matched = new HashSet<string>(StringComparer.Ordinal);
                rustMatchedVariants[rustEnum.Name] = matched;
            }

            RustApiCatalog.RustMember? rustVariant = rustEnum.Variants.FirstOrDefault(
                v => string.Equals(v.Name, variantRecord.Name, StringComparison.Ordinal));
            if (rustVariant != null)
            {
                matched.Add(rustVariant.Name);
            }
            else
            {
                context.ReportDiagnostic(Diagnostic.Create(
                    DiagnosticDescriptors.MissingRustTwin,
                    PrimaryLocation(variantRecord),
                    "record variant",
                    variantRecord.Name));
            }
        }

        private static void RecordSeedMatch(
            HashSet<string>? seedMatches,
            string crateName,
            string assemblyName,
            string rustKind,
            string rustName,
            string csTwin)
        {
            if (seedMatches != null)
            {
                seedMatches.Add(
                    crateName + "\t" + assemblyName + "\t" + rustKind + "\t" + rustName + "\t" + csTwin);
            }
        }

        private static void MatchStaticModuleMembers(
            CompilationAnalysisContext context,
            Compilation compilation,
            INamedTypeSymbol csType,
            List<RustApiCatalog.RustMember> moduleFreeItems,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins)
        {
            var methodFamilies = new Dictionary<string, List<IMethodSymbol>>(StringComparer.Ordinal);

            foreach (ISymbol member in csType.GetMembers())
            {
                if (member.IsImplicitlyDeclared || member.DeclaredAccessibility != Accessibility.Public)
                {
                    continue;
                }

                if (member is INamedTypeSymbol)
                {
                    continue;
                }

                if (member is IMethodSymbol method)
                {
                    if (method.MethodKind != MethodKind.Ordinary || IsLanguageObjectMethod(method))
                    {
                        continue;
                    }

                    if (TwinForwardingDetector.IsForwardingOverload(method, compilation))
                    {
                        continue;
                    }

                    if (!methodFamilies.TryGetValue(method.Name, out List<IMethodSymbol>? family))
                    {
                        family = new List<IMethodSymbol>();
                        methodFamilies[method.Name] = family;
                    }

                    family.Add(method);
                    continue;
                }

                if (member is IPropertySymbol prop)
                {
                    if (LanguageObjectProperties.Contains(prop.Name) || prop.IsIndexer)
                    {
                        continue;
                    }

                    if (!MatchPropertyToFreeItems(
                        csType.Name,
                        prop,
                        moduleFreeItems,
                        matchedFreeItems,
                        matchedFreeItemTwins))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(prop),
                            "property",
                            csType.Name + "." + prop.Name));
                    }

                    continue;
                }

                if (member is IFieldSymbol field)
                {
                    if (!MatchConstToFreeItems(
                        csType.Name,
                        field.Name,
                        moduleFreeItems,
                        matchedFreeItems,
                        matchedFreeItemTwins))
                    {
                        context.ReportDiagnostic(Diagnostic.Create(
                            DiagnosticDescriptors.MissingRustTwin,
                            PrimaryLocation(field),
                            field.IsConst ? "constant" : "field",
                            csType.Name + "." + field.Name));
                    }

                    continue;
                }

                if (member is IEventSymbol evt)
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(evt),
                        "event",
                        csType.Name + "." + evt.Name));
                }
            }

            foreach (KeyValuePair<string, List<IMethodSymbol>> kvp in methodFamilies)
            {
                if (!MatchMethodFamilyToFreeItems(
                    csType.Name,
                    kvp.Key,
                    kvp.Value,
                    moduleFreeItems,
                    matchedFreeItems,
                    matchedFreeItemTwins))
                {
                    context.ReportDiagnostic(Diagnostic.Create(
                        DiagnosticDescriptors.MissingRustTwin,
                        PrimaryLocation(kvp.Value[0]),
                        "method",
                        csType.Name + "." + kvp.Key));
                }
            }
        }
    }
}
