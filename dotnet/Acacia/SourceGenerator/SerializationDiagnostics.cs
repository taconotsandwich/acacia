using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// The serialization errors every generator reports under one id, whichever storage finds
    /// them: data assets, saves, options, editor window state, network messages and the ECS
    /// data layer.
    /// </summary>
    internal static class SerializationDiagnostics
    {
        private const string Category = "Acacia.Serialization";

        /// <summary>
        /// A stored field or RPC parameter whose type the storage cannot hold: "Field 'path'" or
        /// "Parameter 'name'", owner, type, storage, reason.
        /// </summary>
        internal static readonly DiagnosticDescriptor UnsupportedFieldRule = new DiagnosticDescriptor(
            "ACASER001",
            "Unsupported serialized field type",
            "{0} on '{1}' uses '{2}', which {3} cannot store: {4}",
            Category,
            DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        internal static readonly DiagnosticDescriptor DuplicateShortNameRule = new DiagnosticDescriptor(
            "ACASER002",
            "Data asset [Reference] implementations need distinct short names",
            "'[Reference]' base '{0}' has two implementations named '{1}'",
            Category,
            DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        internal static readonly DiagnosticDescriptor FormerNameInUseRule = new DiagnosticDescriptor(
            "ACASER003",
            "[FormerlyNamed] name is already in use",
            "'[FormerlyNamed]' name '{0}' is already used by another {1}",
            Category,
            DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        internal static readonly DiagnosticDescriptor ReservedTypeFieldRule = new DiagnosticDescriptor(
            "ACASER004",
            "Data asset [Reference] implementation has a field named 'type'",
            "'type' is a reserved key in data assets; '[Reference]' implementations cannot have a field named 'type'",
            Category,
            DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        /// <summary>A type the storage cannot hold at all: type, storage, reason.</summary>
        internal static readonly DiagnosticDescriptor UnstorableTypeRule = new DiagnosticDescriptor(
            "ACASER005",
            "Serialized type cannot be stored",
            "'{0}' cannot be stored as {1}: {2}",
            Category,
            DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        /// <summary>
        /// The error for <paramref name="problem"/> of <paramref name="owner"/> in
        /// <paramref name="storage"/>: ACASER001 at the field that leads to it, or ACASER005
        /// at the type when the problem is the type's own.
        /// </summary>
        internal static Diagnostic For(TreeCodecGenerator.Problem problem, INamedTypeSymbol owner, string storage)
        {
            Location location = (problem.Field ?? (ISymbol)owner).Locations.FirstOrDefault() ?? Location.None;
            string name = owner.ToDisplayString();
            return problem.Path.Length == 0
                ? Diagnostic.Create(UnstorableTypeRule, location, name, storage, problem.Detail)
                : Diagnostic.Create(
                    UnsupportedFieldRule,
                    location,
                    $"Field '{problem.Path}'",
                    name,
                    problem.Type,
                    storage,
                    problem.Detail
                );
        }
    }
}
