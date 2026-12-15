using System;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static readonly DiagnosticDescriptor InvalidWindowStateRule = new DiagnosticDescriptor(
            "ACACIA702",
            "Unsupported editor window state",
            "{0}",
            "Acacia.Editor",
            DiagnosticSeverity.Error,
            true
        );

        // The window state rules the tree codec cannot see: a [SerializeField]
        // the state never holds, and state the host cannot read into a new
        // window. The tree codec checks the stored field types itself.
        private static Diagnostic? WindowStateDiagnostic(
            Compilation compilation,
            INamedTypeSymbol type,
            INamedTypeSymbol windowBase
        )
        {
            bool IsStop(INamedTypeSymbol current) => SymbolEqualityComparer.Default.Equals(current, windowBase);
            for (INamedTypeSymbol? current = type; current is not null && !IsStop(current); current = current.BaseType)
            {
                foreach (
                    IFieldSymbol field in current
                        .GetMembers()
                        .OfType<IFieldSymbol>()
                        .OrderBy(f => f.Name, StringComparer.Ordinal)
                )
                {
                    if (!GeneratorFields.HasSerializeField(field) || GeneratorFields.HasNonSerialized(field))
                        continue;
                    if (field.IsImplicitlyDeclared)
                        return WindowStateError(
                            field,
                            type,
                            $"Window state '{field}' is an implicit backing field; apply [SerializeField] to a "
                                + "declared field."
                        );
                    if (field.IsStatic || field.IsConst || field.IsReadOnly)
                        return WindowStateError(
                            field,
                            type,
                            $"Window state field '{field}' must not be static, const or readonly."
                        );
                }
            }
            if (GeneratorFields.Collect(type, compilation.Assembly, IsStop).Count == 0)
                return null;
            if (IsInGenericType(type))
                return WindowStateError(type, type, $"Window state type '{type}' must be nongeneric.");
            if (!compilation.IsSymbolAccessibleWithin(type, compilation.Assembly))
                return WindowStateError(
                    type,
                    type,
                    $"Window state type '{type}' must be accessible to generated code."
                );
            if (!GeneratorTypes.HasCallableParameterlessConstructor(type, compilation))
                return WindowStateError(
                    type,
                    type,
                    $"Window state type '{type}' needs an accessible parameterless constructor."
                );
            return null;
        }

        private static Diagnostic WindowStateError(ISymbol symbol, INamedTypeSymbol window, string message) =>
            Diagnostic.Create(
                InvalidWindowStateRule,
                symbol.Locations.FirstOrDefault(location => location.IsInSource) ?? window.Locations.FirstOrDefault(),
                message
            );
    }
}
