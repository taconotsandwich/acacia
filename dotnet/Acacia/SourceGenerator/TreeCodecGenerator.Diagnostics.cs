using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        private const string DataAssetMessage = "Data asset '{0}' cannot be loaded: {1}";

        // A data asset reports under the persistence ids, which PersistenceGenerator also
        // declares, so a field rule has one id whichever generator finds the field.
#pragma warning disable RS1019

        private static readonly DiagnosticDescriptor UnsupportedDataAssetRule =
            new DiagnosticDescriptor(
                "ACAPERSIST001",
                "Unsupported data asset field",
                DataAssetMessage,
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor InaccessibleDataAssetRule =
            new DiagnosticDescriptor(
                "ACAPERSIST002",
                "Data asset type must be accessible to generated codecs",
                DataAssetMessage,
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor SerializableDataAssetRule =
            new DiagnosticDescriptor(
                "ACAPERSIST003",
                "Nested data asset field type must be marked Serializable",
                DataAssetMessage,
                "Acacia.Persistence",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);
#pragma warning restore RS1019

        /// <summary>
        /// One error per data asset declared in the compilation that has no codec, since it
        /// loads only through its codec. It points at the field that leads to the problem, or
        /// at the type when the problem is the type's own.
        /// </summary>
        private static IEnumerable<Diagnostic> DataAssetDiagnostics(IEnumerable<ObjectModel> objects)
        {
            foreach (ObjectModel model in objects
                .Where(model => model.DataAsset && model.Owned && model.Problem != null)
                .OrderBy(model => model.Canonical, StringComparer.Ordinal))
            {
                Problem problem = model.Problem!;
                Location location = (problem.Field ?? (ISymbol)model.Symbol).Locations.FirstOrDefault() ?? Location.None;
                yield return Diagnostic.Create(Rule(problem.Kind), location, model.Symbol.ToDisplayString(), problem.Describe());
            }
        }

        private static DiagnosticDescriptor Rule(ProblemKind kind)
        {
            switch (kind)
            {
                case ProblemKind.InaccessibleType: return InaccessibleDataAssetRule;
                case ProblemKind.NeedsSerializable: return SerializableDataAssetRule;
                default: return UnsupportedDataAssetRule;
            }
        }
    }
}
