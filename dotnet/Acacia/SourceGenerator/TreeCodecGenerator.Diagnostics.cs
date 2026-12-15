using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        /// <summary>
        /// One error per data asset declared in the compilation that has no codec, since it
        /// loads only through its codec. It points at the field that leads to the problem, or
        /// at the type when the problem is the type's own.
        /// </summary>
        private static IEnumerable<Diagnostic> DataAssetDiagnostics(IEnumerable<ObjectModel> objects) =>
            objects
                .Where(model => model.DataAsset && model.Owned && model.Problem != null)
                .OrderBy(model => model.Canonical, StringComparer.Ordinal)
                .Select(model => SerializationDiagnostics.For(model.Problem!, model.Symbol, "a data asset"));

        /// <summary>
        /// One error per type declared in the compilation whose <c>[Version]</c> is negative: its
        /// codec would store a <c>$version</c> that no read accepts.
        /// </summary>
        private static IEnumerable<Diagnostic> VersionDiagnostics(IEnumerable<ObjectModel> objects) =>
            objects
                .Where(model => model.Owned && model.Version < GeneratorTypes.DefaultTreeVersion)
                .OrderBy(model => model.Canonical, StringComparer.Ordinal)
                .Select(model =>
                    Diagnostic.Create(
                        SerializationDiagnostics.UnstorableTypeRule,
                        model.Symbol.Locations.FirstOrDefault() ?? Location.None,
                        model.Symbol.ToDisplayString(),
                        model.DataAsset ? "a data asset"
                            : IsWindow(model.Symbol) ? "editor window state"
                            : "a value tree",
                        "the type's [Version] must be non-negative"
                    )
                );
    }
}
