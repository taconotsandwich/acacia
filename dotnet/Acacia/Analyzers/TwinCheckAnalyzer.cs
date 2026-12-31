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
        private const string PackageFilteredSymbol = "ACACIA_ENGINE_PACKAGE_FILTERED";

        /// <summary>
        /// C# types that pair with a Rust derive helper attribute instead of a Rust type: the
        /// Rust helper's normalized name against the C# type name.
        /// </summary>
        private static readonly Dictionary<string, string> AttributeHelperTypeTwins = new Dictionary<string, string>(
            StringComparer.Ordinal
        )
        {
            { "INetSerializable", "netserializable" },
        };

        private static readonly HashSet<string> ScriptFacingAssemblies = new HashSet<string>(
            new[] { "Acacia.Engine", "Acacia.Editor", "Acacia.Testing" },
            StringComparer.Ordinal
        );

        /// <summary>
        /// The operations of a Rust flag set that a C# <c>[Flags]</c> enum has as operators,
        /// <c>HasFlag</c>, a cast and <c>Enum.Parse</c>.
        /// </summary>
        private static readonly HashSet<string> BitflagsMethods = new HashSet<string>(
            new[]
            {
                "all",
                "bits",
                "complement",
                "contains",
                "difference",
                "empty",
                "from_bits",
                "from_bits_retain",
                "from_bits_truncate",
                "from_name",
                "insert",
                "intersection",
                "intersects",
                "is_all",
                "is_empty",
                "iter",
                "iter_names",
                "remove",
                "set",
                "symmetric_difference",
                "toggle",
                "union",
                "with",
            },
            StringComparer.Ordinal
        );

        /// <summary>
        /// The name conversions of a Rust unit enum that a C# enum has as <c>ToString</c> and
        /// <c>Enum.Parse</c>.
        /// </summary>
        private static readonly HashSet<string> EnumNameMethods = new HashSet<string>(
            new[] { "name", "as_str", "from_name" },
            StringComparer.Ordinal
        );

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
            StringComparer.Ordinal
        );

        private static readonly HashSet<string> LanguageObjectProperties = new HashSet<string>(
            new[] { "EqualityContract" },
            StringComparer.Ordinal
        );

        public override ImmutableArray<DiagnosticDescriptor> SupportedDiagnostics =>
            ImmutableArray.Create(
                DiagnosticDescriptors.MissingRustTwin,
                DiagnosticDescriptors.MissingCSharpTwin,
                DiagnosticDescriptors.NameMismatch,
                DiagnosticDescriptors.TwinSeedMatch
            );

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
                string.Equals(Path.GetFileName(file.Path), RustApiFileName, StringComparison.OrdinalIgnoreCase)
            );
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
            var report = new TwinReport();
            bool emitSeed =
                context.Options.AnalyzerConfigOptionsProvider.GlobalOptions.TryGetValue(
                    "build_property.AcaciaEmitTwinSeed",
                    out string? emitSeedRaw
                ) && string.Equals(emitSeedRaw, "true", StringComparison.OrdinalIgnoreCase);
            var seedMatches = emitSeed ? new HashSet<string>(StringComparer.Ordinal) : null;
            var matchedFreeItemTwins = emitSeed ? new Dictionary<RustApiCatalog.RustMember, string>() : null;
            INamedTypeSymbol? assetBaseType = compilation.GetTypeByMetadataName("Acacia.Engine.Asset");
            INamedTypeSymbol? exceptionBaseType = compilation.GetTypeByMetadataName("System.Exception");
            INamedTypeSymbol? attributeBaseType = compilation.GetTypeByMetadataName("System.Attribute");

            var publicTypes = new List<INamedTypeSymbol>();
            CollectPublicTypes(compilation.Assembly.GlobalNamespace, publicTypes);

            var derivedTypesByBase = new Dictionary<INamedTypeSymbol, List<INamedTypeSymbol>>(
                SymbolEqualityComparer.Default
            );
            foreach (INamedTypeSymbol type in publicTypes)
            {
                if (type.IsSealed && type.BaseType != null)
                {
                    if (!derivedTypesByBase.TryGetValue(type.BaseType, out List<INamedTypeSymbol>? subs))
                    {
                        subs = new List<INamedTypeSymbol>();
                        derivedTypesByBase[type.BaseType] = subs;
                    }

                    subs.Add(type);
                }
            }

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
                SymbolEqualityComparer.Default
            );
            var recordVariantsByOwner = new Dictionary<INamedTypeSymbol, List<INamedTypeSymbol>>(
                SymbolEqualityComparer.Default
            );

            foreach (INamedTypeSymbol type in publicTypes)
            {
                if (type.TypeKind == TypeKind.Enum && type.Name.EndsWith("Kind", StringComparison.Ordinal))
                {
                    string ownerName = type.Name.Substring(0, type.Name.Length - "Kind".Length);
                    if (
                        catalog.TypesByName.TryGetValue(ownerName, out RustApiCatalog.RustTypeInfo? rustInfo)
                        && rustInfo.EffectiveKind == "data_enum"
                        && typesByName.TryGetValue(ownerName, out List<INamedTypeSymbol>? owners)
                    )
                    {
                        INamedTypeSymbol? readonlyStruct = owners.FirstOrDefault(o =>
                            o.TypeKind == TypeKind.Struct && o.IsReadOnly
                        );
                        if (readonlyStruct != null)
                        {
                            kindEnumOwners[type] = readonlyStruct;
                        }
                    }
                }

                if (
                    type.IsRecord
                    && type.IsSealed
                    && type.BaseType != null
                    && type.BaseType.IsRecord
                    && type.BaseType.IsAbstract
                )
                {
                    INamedTypeSymbol owner = type.BaseType;
                    if (
                        catalog.TypesByName.TryGetValue(owner.Name, out RustApiCatalog.RustTypeInfo? rustInfo)
                        && rustInfo.EffectiveKind == "data_enum"
                    )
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
            var rustMatchedMembers = new Dictionary<string, HashSet<RustApiCatalog.RustMember>>(StringComparer.Ordinal);
            var rustMatchedVariants = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);
            var matchedFreeItems = new HashSet<RustApiCatalog.RustMember>();
            var matchedAttributes = new HashSet<string>(StringComparer.Ordinal);
            var staticScopeByHome = new Dictionary<string, string>(StringComparer.Ordinal);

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
                    MatchKindEnumVariants(report, csType, rustEnum, rustMatchedVariants);
                    continue;
                }

                if (recordVariantOwners.TryGetValue(csType, out INamedTypeSymbol? recordOwner))
                {
                    RustApiCatalog.RustTypeInfo rustEnum = catalog.TypesByName[recordOwner.Name];
                    MatchRecordVariantType(report, csType, recordOwner, rustEnum, rustMatchedVariants);
                    continue;
                }

                // C# interface mapped to a Rust derive helper attribute.
                if (
                    csType.TypeKind == TypeKind.Interface
                    && AttributeHelperTypeTwins.TryGetValue(csType.Name, out string? helperKey)
                    && catalog.AttributesByNormalized.TryGetValue(helperKey, out RustApiCatalog.RustMember? helper)
                    && helper.Detail == "derive_helper"
                )
                {
                    matchedAttributes.Add(helperKey);
                    RecordSeedMatch(
                        seedMatches,
                        helper.CrateName,
                        assemblyName!,
                        "attribute",
                        helper.Name,
                        csType.Name
                    );
                    // The interface also pairs with a Rust trait of the same name, when there is one.
                    if (FindRustTwinType(csType, assetBaseType, exceptionBaseType, catalog) == null)
                    {
                        continue;
                    }
                }

                // C# <X>Attribute <-> Rust helper attribute `x`.
                bool isAttributeType =
                    attributeBaseType != null
                    && DerivesFrom(csType, attributeBaseType)
                    && csType.Name.EndsWith("Attribute", StringComparison.Ordinal)
                    && csType.Name.Length > "Attribute".Length;
                if (isAttributeType)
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
                            csType.Name
                        );
                        continue;
                    }
                }

                RustApiCatalog.RustTypeInfo? rustType = FindRustTwinType(
                    csType,
                    assetBaseType,
                    exceptionBaseType,
                    catalog
                );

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
                        report,
                        compilation,
                        csType,
                        moduleFreeItems,
                        matchedFreeItems,
                        matchedFreeItemTwins
                    );
                    staticScopeByHome[NameConventions.NormalizeIdentifierWords(csType.Name)] = TwinReport.StaticScope(
                        NameConventions.NormalizeIdentifierWords(csType.Name)
                    );
                    continue;
                }

                if (rustType == null)
                {
                    string pairName =
                        isAttributeType ? csType.Name.Substring(0, csType.Name.Length - "Attribute".Length)
                        : csType.TypeKind == TypeKind.Interface && IsInterfacePrefixed(csType.Name)
                            ? csType.Name.Substring(1)
                        : csType.Name;
                    report.CsMissing(
                        isAttributeType ? TwinReport.AttributeScope : TwinReport.TypeScope,
                        PrimaryLocation(csType),
                        TypeKindLabel(csType),
                        csType.Name,
                        pairName
                    );
                    continue;
                }

                matchedRustTypes.Add(rustType.Name);
                RecordSeedMatch(
                    seedMatches,
                    rustType.CrateName,
                    assemblyName!,
                    rustType.Kind,
                    rustType.Name,
                    csType.Name
                );
                if (
                    !rustMatchedMembers.TryGetValue(
                        rustType.Name,
                        out HashSet<RustApiCatalog.RustMember>? matchedMembers
                    )
                )
                {
                    matchedMembers = new HashSet<RustApiCatalog.RustMember>();
                    rustMatchedMembers[rustType.Name] = matchedMembers;
                }

                if (!rustMatchedVariants.TryGetValue(rustType.Name, out HashSet<string>? matchedVariants))
                {
                    matchedVariants = new HashSet<string>(StringComparer.Ordinal);
                    rustMatchedVariants[rustType.Name] = matchedVariants;
                }

                bool hasKindEnum = kindEnumOwners.Values.Any(owner =>
                    SymbolEqualityComparer.Default.Equals(owner, csType)
                );
                bool hasRecordVariants = recordVariantsByOwner.ContainsKey(csType);

                // Type-only external glam entries pair the math type without enumerating glam's own members.
                if (
                    IsMathematicsGlamTwin(csType, rustType)
                    && rustType.Members.Count == 0
                    && rustType.Variants.Count == 0
                )
                {
                    continue;
                }

                MatchTypeMembers(
                    report,
                    compilation,
                    csType,
                    rustType,
                    moduleFreeItems,
                    hasKindEnum,
                    hasRecordVariants,
                    derivedTypesByBase,
                    matchedMembers,
                    matchedVariants,
                    matchedFreeItems,
                    matchedFreeItemTwins
                );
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
                    context.ReportDiagnostic(
                        Diagnostic.Create(
                            DiagnosticDescriptors.TwinSeedMatch,
                            Location.None,
                            cols[0],
                            cols[1],
                            cols[2],
                            cols[3],
                            cols[4]
                        )
                    );
                }
            }

            // Direction 2 compares against the complete checked-in Rust catalog; a
            // package-filtered C# compilation intentionally omits disabled packages'
            // files and conditional members, so only an unfiltered assembly can
            // judge missing C# twins or pair unmatched Rust items for ACAAPI010.
            if (!IsPackageFiltered(compilation))
            {
                CollectUnmatchedRustItems(
                    compilation,
                    assetBaseType,
                    exceptionBaseType,
                    catalog,
                    matchedRustTypes,
                    rustMatchedMembers,
                    rustMatchedVariants,
                    matchedFreeItems,
                    matchedAttributes,
                    staticScopeByHome,
                    report
                );
            }

            report.Flush(context, assemblyName!);
        }

        private static bool IsPackageFiltered(Compilation compilation)
        {
            foreach (SyntaxTree tree in compilation.SyntaxTrees)
            {
                if (tree.Options.PreprocessorSymbolNames.Contains(PackageFilteredSymbol))
                {
                    return true;
                }
            }

            return false;
        }

        private static void CollectUnmatchedRustItems(
            Compilation compilation,
            INamedTypeSymbol? assetBaseType,
            INamedTypeSymbol? exceptionBaseType,
            RustApiCatalog catalog,
            HashSet<string> matchedRustTypes,
            Dictionary<string, HashSet<RustApiCatalog.RustMember>> rustMatchedMembers,
            Dictionary<string, HashSet<string>> rustMatchedVariants,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            HashSet<string> matchedAttributes,
            Dictionary<string, string> staticScopeByHome,
            TwinReport report
        )
        {
            HashSet<string> referencedTwinnedRustTypes = CollectReferencedTwinnedRustTypes(
                compilation,
                assetBaseType,
                exceptionBaseType,
                catalog
            );

            foreach (KeyValuePair<string, RustApiCatalog.RustTypeInfo> kvp in catalog.TypesByName)
            {
                RustApiCatalog.RustTypeInfo rustType = kvp.Value;
                if (NameConventions.IsExcludedInteropTypeName(rustType.Name))
                {
                    continue;
                }

                if (!matchedRustTypes.Contains(rustType.Name))
                {
                    if (referencedTwinnedRustTypes.Contains(rustType.Name))
                    {
                        continue;
                    }

                    bool emitMissingTwin =
                        !string.Equals(rustType.CrateName, "glam", StringComparison.Ordinal)
                        && !IsUnpairedRustErrorType(rustType);
                    report.RustMissing(
                        TwinReport.TypeScope,
                        rustType.Kind,
                        rustType.Name,
                        rustType.CrateName,
                        rustType.Name,
                        emitMissingTwin: emitMissingTwin
                    );
                    continue;
                }

                HashSet<RustApiCatalog.RustMember> matchedMembers = rustMatchedMembers.TryGetValue(
                    rustType.Name,
                    out HashSet<RustApiCatalog.RustMember>? mm
                )
                    ? mm
                    : new HashSet<RustApiCatalog.RustMember>();
                HashSet<string> matchedVariants = rustMatchedVariants.TryGetValue(
                    rustType.Name,
                    out HashSet<string>? mv
                )
                    ? mv
                    : new HashSet<string>(StringComparer.Ordinal);

                foreach (RustApiCatalog.RustMember variant in rustType.Variants)
                {
                    if (!matchedVariants.Contains(variant.Name))
                    {
                        report.RustMissing(
                            TwinReport.VariantsScope(rustType.Name),
                            "variant",
                            rustType.Name + "::" + variant.Name,
                            variant.CrateName,
                            variant.Name
                        );
                    }
                }

                foreach (RustApiCatalog.RustMember member in rustType.Members)
                {
                    if (matchedMembers.Contains(member) || IsEnumAllConstant(rustType, member))
                    {
                        continue;
                    }

                    report.RustMissing(
                        TwinReport.MembersScope(rustType.Name),
                        member.IsTraitMethod ? "trait method" : member.Kind,
                        member.TypeName + "::" + member.Name,
                        member.CrateName,
                        member.Name,
                        member.IsAssociated
                    );
                }
            }

            foreach (RustApiCatalog.RustMember freeItem in catalog.FreeItems)
            {
                if (matchedFreeItems.Contains(freeItem))
                {
                    continue;
                }

                string freeScope = TwinReport.FreeScope;
                foreach (string home in freeItem.ModuleHomes)
                {
                    if (staticScopeByHome.TryGetValue(home, out string? staticScope))
                    {
                        freeScope = staticScope;
                        break;
                    }
                }

                report.RustMissing(freeScope, freeItem.Kind, freeItem.Name, freeItem.CrateName, freeItem.Name);
            }

            foreach (KeyValuePair<string, RustApiCatalog.RustMember> kvp in catalog.AttributesByNormalized)
            {
                if (matchedAttributes.Contains(kvp.Key))
                {
                    continue;
                }

                RustApiCatalog.RustMember attr = kvp.Value;
                report.RustMissing(TwinReport.AttributeScope, "attribute", attr.Name, attr.CrateName, attr.Name);
            }
        }

        private static bool IsUnpairedRustErrorType(RustApiCatalog.RustTypeInfo rustType)
        {
            return (
                    rustType.EffectiveKind == "data_enum"
                    || rustType.EffectiveKind == "enum"
                    || rustType.EffectiveKind == "struct"
                )
                && rustType.Name.Length > "Error".Length
                && rustType.Name.EndsWith("Error", StringComparison.Ordinal);
        }

        private static HashSet<string> CollectReferencedTwinnedRustTypes(
            Compilation compilation,
            INamedTypeSymbol? assetBaseType,
            INamedTypeSymbol? exceptionBaseType,
            RustApiCatalog catalog
        )
        {
            var twinned = new HashSet<string>(StringComparer.Ordinal);
            foreach (IAssemblySymbol referencedAssembly in compilation.SourceModule.ReferencedAssemblySymbols)
            {
                if (!ScriptFacingAssemblies.Contains(referencedAssembly.Name))
                {
                    continue;
                }

                var referencedTypes = new List<INamedTypeSymbol>();
                CollectPublicTypes(referencedAssembly.GlobalNamespace, referencedTypes, skipNoRustTwin: false);
                foreach (INamedTypeSymbol refType in referencedTypes)
                {
                    if (NameConventions.IsExcludedInteropTypeName(refType.Name))
                    {
                        continue;
                    }

                    RustApiCatalog.RustTypeInfo? rustType = FindRustTwinType(
                        refType,
                        assetBaseType,
                        exceptionBaseType,
                        catalog
                    );
                    if (rustType != null)
                    {
                        twinned.Add(rustType.Name);
                    }
                }
            }

            return twinned;
        }

        private static bool IsEnumAllConstant(RustApiCatalog.RustTypeInfo rustType, RustApiCatalog.RustMember member)
        {
            return string.Equals(member.Kind, "const", StringComparison.Ordinal)
                && string.Equals(member.Name, "ALL", StringComparison.Ordinal)
                && (rustType.EffectiveKind == "enum" || rustType.EffectiveKind == "data_enum");
        }

        /// <summary>
        /// Whether C# members of one name belong to their type, for the name pairing: true when all
        /// are static and false when none is. Null when they mix, or when the class is static, since
        /// a member of a C# static class pairs with Rust members of either kind.
        /// </summary>
        private static bool? PairingStatic(INamedTypeSymbol csType, params bool[] isStatic)
        {
            bool anyStatic = isStatic.Contains(true);
            if (csType.IsStatic || (anyStatic && isStatic.Contains(false)))
            {
                return null;
            }

            return anyStatic;
        }

        private static void MatchKindEnumVariants(
            TwinReport report,
            INamedTypeSymbol kindEnum,
            RustApiCatalog.RustTypeInfo rustEnum,
            Dictionary<string, HashSet<string>> rustMatchedVariants
        )
        {
            if (!rustMatchedVariants.TryGetValue(rustEnum.Name, out HashSet<string>? matched))
            {
                matched = new HashSet<string>(StringComparer.Ordinal);
                rustMatchedVariants[rustEnum.Name] = matched;
            }

            foreach (IFieldSymbol member in kindEnum.GetMembers().OfType<IFieldSymbol>())
            {
                if (
                    member.IsImplicitlyDeclared
                    || member.DeclaredAccessibility != Accessibility.Public
                    || HasNoRustTwin(member)
                )
                {
                    continue;
                }

                RustApiCatalog.RustMember? rustVariant = rustEnum.Variants.FirstOrDefault(v =>
                    string.Equals(v.Name, member.Name, StringComparison.Ordinal)
                );
                if (rustVariant != null)
                {
                    matched.Add(rustVariant.Name);
                }
                else
                {
                    report.CsMissing(
                        TwinReport.VariantsScope(rustEnum.Name),
                        PrimaryLocation(member),
                        "enum member",
                        kindEnum.Name + "." + member.Name,
                        member.Name
                    );
                }
            }
        }

        private static void MatchRecordVariantType(
            TwinReport report,
            INamedTypeSymbol variantRecord,
            INamedTypeSymbol unionBase,
            RustApiCatalog.RustTypeInfo rustEnum,
            Dictionary<string, HashSet<string>> rustMatchedVariants
        )
        {
            if (!rustMatchedVariants.TryGetValue(rustEnum.Name, out HashSet<string>? matched))
            {
                matched = new HashSet<string>(StringComparer.Ordinal);
                rustMatchedVariants[rustEnum.Name] = matched;
            }

            RustApiCatalog.RustMember? rustVariant = rustEnum.Variants.FirstOrDefault(v =>
                string.Equals(v.Name, variantRecord.Name, StringComparison.Ordinal)
                || NamesVariantOfUnion(variantRecord.Name, unionBase.Name, v.Name)
            );
            if (rustVariant != null)
            {
                matched.Add(rustVariant.Name);
            }
            else
            {
                report.CsMissing(
                    TwinReport.VariantsScope(rustEnum.Name),
                    PrimaryLocation(variantRecord),
                    "record variant",
                    variantRecord.Name,
                    variantRecord.Name
                );
            }
        }

        private static void RecordSeedMatch(
            HashSet<string>? seedMatches,
            string crateName,
            string assemblyName,
            string rustKind,
            string rustName,
            string csTwin
        )
        {
            if (seedMatches != null)
            {
                seedMatches.Add(crateName + "\t" + assemblyName + "\t" + rustKind + "\t" + rustName + "\t" + csTwin);
            }
        }

        private static void MatchStaticModuleMembers(
            TwinReport report,
            Compilation compilation,
            INamedTypeSymbol csType,
            List<RustApiCatalog.RustMember> moduleFreeItems,
            HashSet<RustApiCatalog.RustMember> matchedFreeItems,
            Dictionary<RustApiCatalog.RustMember, string>? matchedFreeItemTwins
        )
        {
            string scope = TwinReport.StaticScope(NameConventions.NormalizeIdentifierWords(csType.Name));
            var methodFamilies = new Dictionary<string, List<IMethodSymbol>>(StringComparer.Ordinal);

            foreach (ISymbol member in csType.GetMembers())
            {
                if (
                    member.IsImplicitlyDeclared
                    || member.DeclaredAccessibility != Accessibility.Public
                    || HasNoRustTwin(member)
                )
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

                    if (
                        !MatchPropertyToFreeItems(
                            csType.Name,
                            prop,
                            moduleFreeItems,
                            matchedFreeItems,
                            matchedFreeItemTwins
                        )
                    )
                    {
                        report.CsMissing(
                            scope,
                            PrimaryLocation(prop),
                            "property",
                            csType.Name + "." + prop.Name,
                            prop.Name
                        );
                    }

                    continue;
                }

                if (member is IFieldSymbol field)
                {
                    if (
                        !MatchConstToFreeItems(
                            csType.Name,
                            field.Name,
                            moduleFreeItems,
                            matchedFreeItems,
                            matchedFreeItemTwins
                        )
                    )
                    {
                        report.CsMissing(
                            scope,
                            PrimaryLocation(field),
                            field.IsConst ? "constant" : "field",
                            csType.Name + "." + field.Name,
                            field.Name
                        );
                    }

                    continue;
                }

                if (member is IEventSymbol evt)
                {
                    report.CsMissing(scope, PrimaryLocation(evt), "event", csType.Name + "." + evt.Name, evt.Name);
                }
            }

            foreach (KeyValuePair<string, List<IMethodSymbol>> kvp in methodFamilies)
            {
                if (
                    !MatchMethodFamilyToFreeItems(
                        csType.Name,
                        kvp.Key,
                        kvp.Value,
                        moduleFreeItems,
                        matchedFreeItems,
                        matchedFreeItemTwins
                    )
                )
                {
                    report.CsMissing(
                        scope,
                        PrimaryLocation(kvp.Value[0]),
                        "method",
                        csType.Name + "." + kvp.Key,
                        kvp.Key
                    );
                }
            }
        }
    }
}
