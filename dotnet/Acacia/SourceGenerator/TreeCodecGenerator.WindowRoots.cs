using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// Editor windows as tree codec roots. A window stores the fields declared between it and
    /// <c>EditorWindow</c>, by the <see cref="GeneratorFields"/> rule, and needs neither
    /// <c>[Serializable]</c> nor a constructor: its host creates it, and the codec reads into
    /// that instance.
    /// </summary>
    public partial class TreeCodecGenerator
    {
        /// <summary>True when <paramref name="type"/> is a class deriving from <c>Acacia.Editor.Windows.EditorWindow</c>.</summary>
        internal static bool IsWindow(INamedTypeSymbol type) =>
            type.TypeKind == TypeKind.Class && GeneratorTypes.InheritsFrom(type, IsWindowBase);

        private static bool IsWindowBase(INamedTypeSymbol type) =>
            GeneratorTypes.IsDefinedType(type, "Acacia.Editor", "Acacia.Editor.Windows", "EditorWindow");

        /// <summary>One error per window without a codec, at the field that leads to the problem.</summary>
        private static IEnumerable<Diagnostic> WindowDiagnostics(IEnumerable<ObjectModel> objects)
        {
            foreach (ObjectModel model in objects
                .Where(model => model.Problem != null && IsWindow(model.Symbol))
                .OrderBy(model => model.Canonical, StringComparer.Ordinal))
            {
                Problem problem = model.Problem!;
                Location location = (problem.Field ?? (ISymbol)model.Symbol).Locations.FirstOrDefault() ?? Location.None;
                yield return Diagnostic.Create(
                    BehaviourRegistrationGenerator.InvalidWindowStateRule,
                    location,
                    $"Editor window '{model.Symbol.ToDisplayString()}' state cannot be stored: {problem.Describe()}");
            }
        }

        internal sealed partial class ModelBuilder
        {
            /// <summary>
            /// Adds <paramref name="type"/> as a window root when it is a window generated code
            /// can name. True for every window, so no other root rule applies to one.
            /// </summary>
            private bool AddWindowRoot(INamedTypeSymbol type, List<ObjectModel> roots)
            {
                if (!IsWindow(type))
                    return false;
                if (!IsAccessible(type))
                    return true;
                var model = new ObjectModel(
                    type,
                    type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                    type.CanonicalName(),
                    isClass: true,
                    owned: true,
                    dataAsset: false);
                _objects.Add(type, model);
                _pending.Enqueue(model);
                roots.Add(model);
                return true;
            }

            /// <summary>Where the stored fields of a window end: at <c>EditorWindow</c>; null for any other type.</summary>
            private static Func<INamedTypeSymbol, bool>? WindowStop(INamedTypeSymbol type) =>
                IsWindow(type) ? IsWindowBase : (Func<INamedTypeSymbol, bool>?)null;

            /// <summary>A field never holds a window by value.</summary>
            private static Shape WindowValue(ITypeSymbol type) =>
                Unsupported(type, ProblemKind.UnsupportedType, "an editor window is not stored by value");
        }

        internal sealed partial class Emitter
        {
            /// <summary>The create function of a codec: none for a window, which its host creates.</summary>
            private static string Create(ObjectModel model) =>
                IsWindow(model.Symbol) ? "null" : "static () => new " + model.Code + "()";
        }
    }
}
