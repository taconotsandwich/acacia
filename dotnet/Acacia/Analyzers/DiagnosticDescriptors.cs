using Microsoft.CodeAnalysis;

namespace Acacia.Analyzers
{
    public static class DiagnosticDescriptors
    {
        private const string Category = "Acacia.Api";

        public static readonly DiagnosticDescriptor AssetHandleSuffix = new DiagnosticDescriptor(
            id: "ACAAPI001",
            title: "Asset handle class must end in Asset after any dimension suffix",
            messageFormat: "Asset handle '{0}' {1}",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Warning,
            isEnabledByDefault: false,
            description: "Every C# class deriving from Acacia.Engine.Asset (data assets included) "
                + "stands for one Rust asset type and must end in 'Asset', placed after any 2D/3D "
                + "dimension suffix."
        );

        public static readonly DiagnosticDescriptor AcronymAndDimensionSpelling = new DiagnosticDescriptor(
            id: "ACAAPI002",
            title: "Use word case for long acronyms and uppercase for two-letter acronyms and dimensions",
            messageFormat: "Identifier '{0}' has invalid spelling: {1}",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "Spell acronyms such as Gpu and Http as words, keep two-letter acronyms uppercase "
                + "and attach 2D or 3D directly to the word."
        );

        public static readonly DiagnosticDescriptor NamespaceEqualsFolder = new DiagnosticDescriptor(
            id: "ACAAPI003",
            title: "Namespace must match the folder path under dotnet/",
            messageFormat: "Namespace '{0}' does not match expected folder namespace '{1}'",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "Authored C# files under dotnet/ must declare the namespace matching their folder "
                + "path under dotnet/ with '/' replaced by '.'."
        );

        public static readonly DiagnosticDescriptor OneTopLevelTypePerFile = new DiagnosticDescriptor(
            id: "ACAAPI004",
            title: "Authored file must hold one top-level type matching the file name",
            messageFormat: "Type '{0}' breaks the file-layout rule: {1}",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "Each authored C# file must hold one top-level type named after the file "
                + "(generic Foo<T> in Foo.cs). Partial parts use Type.<Part>.cs in the same folder, "
                + "each holding only that type."
        );

        public static readonly DiagnosticDescriptor NonPublicNestedTypesOnly = new DiagnosticDescriptor(
            id: "ACAAPI005",
            title: "Nested types must be non-public",
            messageFormat: "Nested type '{0}' must be non-public; move public types to top-level files",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "Nested types are allowed only when non-public, except public sealed record "
                + "variants nested inside their abstract record (data-enum form 2). Other public types "
                + "must live in their own top-level file."
        );

        public static readonly DiagnosticDescriptor NoObsoleteAttribute = new DiagnosticDescriptor(
            id: "ACAAPI006",
            title: "Do not use [Obsolete]",
            messageFormat: "Remove [Obsolete] from '{0}'; renames are outright without migration aliases",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Warning,
            isEnabledByDefault: false,
            description: "Public API renames are outright with no compatibility layer or [Obsolete] "
                + "migration attributes."
        );

        public static readonly DiagnosticDescriptor MissingRustTwin = new DiagnosticDescriptor(
            id: "ACAAPI007",
            title: "Public C# API has no Rust twin",
            messageFormat: "Public C# {0} '{1}' has no matching Rust script-API twin in the checked-in list",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Warning,
            isEnabledByDefault: false,
            description: "Every public C# type and member in a script-facing assembly must have a matching "
                + "Rust twin exported through its crate's pub mod script under the Acacia naming and "
                + "overload-mapping rules.",
            customTags: WellKnownDiagnosticTags.CompilationEnd
        );

        public static readonly DiagnosticDescriptor MissingCSharpTwin = new DiagnosticDescriptor(
            id: "ACAAPI008",
            title: "Public Rust API has no C# twin",
            messageFormat: "Public Rust {0} '{1}' in crate '{2}' has no matching C# twin in assembly '{3}'",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Warning,
            isEnabledByDefault: false,
            description: "Every Rust item exported through a crate's pub mod script (and every public "
                + "member of an exported type) must have a matching C# twin in its target script-facing "
                + "assembly under the Acacia naming and mapping rules.",
            customTags: WellKnownDiagnosticTags.CompilationEnd
        );

        public static readonly DiagnosticDescriptor TwinSeedMatch = new DiagnosticDescriptor(
            id: "ACAAPI009",
            title: "Matched Rust script-seed twin",
            messageFormat: "{0}\t{1}\t{2}\t{3}\t{4}",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Info,
            isEnabledByDefault: false,
            description: "Emits matched Rust item and C# twin pairs when AcaciaEmitTwinSeed=true is "
                + "passed to generate the per-crate pub mod script seed list.",
            customTags: WellKnownDiagnosticTags.CompilationEnd
        );

        public static readonly DiagnosticDescriptor NameMismatch = new DiagnosticDescriptor(
            id: "ACAAPI010",
            title: "Rust and C# name the same item differently",
            messageFormat: "C# {0} '{1}' and Rust {2} '{3}' (crate '{4}') name the same item differently; "
                + "use one name in both languages",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "A public C# item and a public Rust item that have no twin by name, sit in the same "
                + "scope and share most of their words are one concept under two names. Rename one side so "
                + "that both use the same words in the same order.",
            customTags: WellKnownDiagnosticTags.CompilationEnd
        );

        public static readonly DiagnosticDescriptor TwinMarkerNeedsReason = new DiagnosticDescriptor(
            id: "ACAAPI011",
            title: "NoRustTwin and NoCSharpTwin need a reason",
            messageFormat: "[{0}] on '{1}' needs a non-empty reason that says why the item has no {2} twin",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "An item marked [NoRustTwin(\"reason\")] is left out of the Rust twin check, and a "
                + "Rust item named by [assembly: NoCSharpTwin(\"rust::path\", \"reason\")] is left out of the "
                + "C# twin check, so the reason must say why the difference is deliberate."
        );

        public static readonly DiagnosticDescriptor NoCSharpTwinNamesNoItem = new DiagnosticDescriptor(
            id: "ACAAPI012",
            title: "NoCSharpTwin names no Rust item of this assembly",
            messageFormat: "[NoCSharpTwin] names '{0}', which is no Rust script item whose C# twin belongs in "
                + "assembly '{1}'",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "The path of a NoCSharpTwin entry must be the Rust crate name with underscores, '::' "
                + "and the item as ACAAPI008 displays it, and the item must target the assembly that carries "
                + "the entry. A stale or misplaced entry is an error.",
            customTags: WellKnownDiagnosticTags.CompilationEnd
        );

        public static readonly DiagnosticDescriptor NoCSharpTwinHasTwin = new DiagnosticDescriptor(
            id: "ACAAPI013",
            title: "NoCSharpTwin names an item that has a C# twin",
            messageFormat: "[NoCSharpTwin] names '{0}', which has a C# twin in assembly '{1}'; remove the entry",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "An item that has a C# twin needs no NoCSharpTwin entry, so the entry contradicts "
                + "the twin check.",
            customTags: WellKnownDiagnosticTags.CompilationEnd
        );

        public static readonly DiagnosticDescriptor NoCSharpTwinListedTwice = new DiagnosticDescriptor(
            id: "ACAAPI014",
            title: "NoCSharpTwin lists a path twice",
            messageFormat: "[NoCSharpTwin] lists '{0}' more than once in assembly '{1}'",
            category: Category,
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: false,
            description: "Each Rust item is named by at most one NoCSharpTwin entry per assembly.",
            customTags: WellKnownDiagnosticTags.CompilationEnd
        );
    }
}
