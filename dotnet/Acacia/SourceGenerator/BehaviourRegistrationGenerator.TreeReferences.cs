using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        /// <summary>
        /// The <c>[Reference]</c> rules for the value-tree codecs: which fields are references and
        /// which concrete types implement each one, by the same model the native reference
        /// storage uses, so both agree on what a reference field may hold.
        /// </summary>
        internal sealed class TreeReferenceModel
        {
            private readonly ReferenceModelBuilder _builder;

            internal TreeReferenceModel(Compilation compilation)
            {
                _builder = new ReferenceModelBuilder(compilation);
            }

            internal static bool IsReference(IFieldSymbol field) => HasReferenceAttribute(field);

            /// <summary>
            /// The base a <c>[Reference]</c> field holds and the concrete types that implement it,
            /// or null when the reference model rejects the field.
            /// </summary>
            internal ReferenceContractInfo? Contract(IFieldSymbol field) => _builder.AnalyzeField(field);

            /// <summary>Every type the compilation declares, nested types included.</summary>
            internal static IEnumerable<INamedTypeSymbol> CompilationTypes(Compilation compilation) =>
                EnumerateCompilationTypes(compilation.Assembly.GlobalNamespace);

            /// <summary>
            /// The concrete types a <c>[Reference]</c> field can hold, ordered by canonical name.
            /// False when the reference model rejects the field. <paramref name="unclosed"/> is
            /// why a generic implementation of the field's base cannot be closed from it, if one
            /// cannot: the model leaves it out, which a tree must not do silently.
            /// </summary>
            internal bool TryAnalyze(IFieldSymbol field, out List<INamedTypeSymbol> implementers, out string? unclosed)
            {
                implementers = new List<INamedTypeSymbol>();
                ReferenceContractInfo? contract = _builder.AnalyzeField(field);
                unclosed = _builder.Unclosed(field);
                if (contract == null)
                    return false;
                foreach (ReferenceImplementerInfo implementer in contract.Implementers)
                {
                    INamedTypeSymbol? symbol = _builder.QueuedImplementer(implementer.FullyQualifiedName);
                    if (symbol == null)
                        return false;
                    implementers.Add(symbol);
                }
                return true;
            }
        }

        private sealed partial class ReferenceModelBuilder
        {
            /// <summary>The implementer symbol the model accepted under <paramref name="canonicalName"/>.</summary>
            internal INamedTypeSymbol? QueuedImplementer(string canonicalName) =>
                _queuedTypes.Keys.FirstOrDefault(type => type.CanonicalName() == canonicalName);

            /// <summary>
            /// Why a generic implementation of <paramref name="field"/>'s base cannot be closed from it, or null.
            /// </summary>
            internal string? Unclosed(IFieldSymbol field) =>
                _unclosed.TryGetValue(field, out string? detail) ? detail : null;
        }
    }
}
