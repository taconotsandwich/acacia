using System;
using System.Collections.Generic;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// Managed asset importers as tree codec roots. An importer stores the fields declared
    /// between it and <c>AssetImporter</c>, by the <see cref="GeneratorFields"/> rule, and
    /// needs no <c>[Serializable]</c>: the worker constructs it through its declaration entry
    /// and reads stored settings into that instance.
    /// </summary>
    public partial class TreeCodecGenerator
    {
        /// <summary>
        /// True when <paramref name="type"/> is a class deriving from
        /// <c>Acacia.Editor.Assets.AssetImporter</c>.
        /// </summary>
        internal static bool IsImporter(INamedTypeSymbol type) =>
            type.TypeKind == TypeKind.Class && GeneratorTypes.InheritsFrom(type, IsImporterBase);

        private static bool IsImporterBase(INamedTypeSymbol type) =>
            GeneratorTypes.IsDefinedType(type, "Acacia.Editor", "Acacia.Editor.Assets", "AssetImporter");

        internal sealed partial class ModelBuilder
        {
            /// <summary>
            /// Adds <paramref name="type"/> as an importer root when it is an importer generated
            /// code can name. True for every importer, so no other root rule applies to one.
            /// </summary>
            private bool AddImporterRoot(INamedTypeSymbol type, List<ObjectModel> roots)
            {
                if (!IsImporter(type))
                    return false;
                if (!IsAccessible(type))
                    return true;
                var model = new ObjectModel(
                    type,
                    type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                    type.CanonicalName(),
                    isClass: true,
                    owned: true,
                    dataAsset: false
                );
                _objects.Add(type, model);
                _pending.Enqueue(model);
                roots.Add(model);
                return true;
            }

            /// <summary>
            /// Where the stored fields of an importer end: at <c>AssetImporter</c>; null for any other type.
            /// </summary>
            private static Func<INamedTypeSymbol, bool>? ImporterStop(INamedTypeSymbol type) =>
                IsImporter(type) ? IsImporterBase : (Func<INamedTypeSymbol, bool>?)null;

            /// <summary>A field never holds an asset importer by value.</summary>
            private static Shape ImporterValue(ITypeSymbol type) =>
                Unsupported(type, "an asset importer is not stored by value");
        }
    }
}
