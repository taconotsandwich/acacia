using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        private static readonly DiagnosticDescriptor DuplicateShortNameRule =
            new DiagnosticDescriptor(
                "ACASER002",
                "Data asset [Reference] implementations need distinct short names",
                "'[Reference]' base '{0}' has two implementations named '{1}'",
                "Acacia.Serialization",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor ReservedTypeFieldRule =
            new DiagnosticDescriptor(
                "ACASER004",
                "Data asset [Reference] implementation has a field named 'type'",
                "'type' is a reserved key in data assets; '[Reference]' implementations cannot have a field named 'type'",
                "Acacia.Serialization",
                DiagnosticSeverity.Error,
                isEnabledByDefault: true);

        /// <summary>
        /// The rules of the <c>type</c> key, for every <c>[Reference]</c> field a data asset
        /// declared in the compilation reaches: a data asset names an implementation by its
        /// short name, so two implementations of one base cannot share it, and an
        /// implementation cannot have a field that the key would hide.
        /// </summary>
        private static IEnumerable<Diagnostic> DataAssetReferenceDiagnostics(IEnumerable<ObjectModel> objects)
        {
            var diagnostics = new List<Diagnostic>();
            var reported = new HashSet<string>(StringComparer.Ordinal);
            var queue = new Queue<ObjectModel>(objects
                .Where(model => model.DataAsset && model.Owned)
                .OrderBy(model => model.Canonical, StringComparer.Ordinal));
            var reached = new HashSet<ObjectModel>(queue);
            while (queue.Count > 0)
            {
                foreach (FieldModel field in queue.Dequeue().Fields)
                {
                    for (Shape? shape = field.Shape; shape != null; shape = shape.Element)
                    {
                        if (shape.Object != null && reached.Add(shape.Object))
                            queue.Enqueue(shape.Object);
                        if (shape.Kind != ShapeKind.Reference)
                            continue;
                        CheckShortNames(field, shape, reported, diagnostics);
                        foreach (ObjectModel implementer in shape.Implementers)
                        {
                            CheckTypeField(field, implementer, reported, diagnostics);
                            if (reached.Add(implementer))
                                queue.Enqueue(implementer);
                        }
                    }
                }
            }
            return diagnostics;
        }

        private static void CheckShortNames(FieldModel field, Shape shape, HashSet<string> reported, List<Diagnostic> diagnostics)
        {
            foreach (IGrouping<string, ObjectModel> named in shape.Implementers.GroupBy(implementer => implementer.Symbol.Name))
            {
                if (named.Count() < 2 || !reported.Add("name\u001f" + shape.Contract + "\u001f" + named.Key))
                    continue;
                string role = ModelBuilder.RoleOf(field.Symbol.Type).ToDisplayString(SymbolDisplayFormat.MinimallyQualifiedFormat);
                diagnostics.Add(Diagnostic.Create(DuplicateShortNameRule, SourceLocation(field.Symbol), role, named.Key));
            }
        }

        private static void CheckTypeField(FieldModel field, ObjectModel implementer, HashSet<string> reported, List<Diagnostic> diagnostics)
        {
            FieldModel? reserved = implementer.Fields.FirstOrDefault(candidate => candidate.Name == "type");
            if (reserved == null || !reported.Add("type\u001f" + implementer.Canonical))
                return;
            Location location = SourceLocation(reserved.Symbol);
            diagnostics.Add(Diagnostic.Create(ReservedTypeFieldRule, location == Location.None ? SourceLocation(field.Symbol) : location));
        }

        private static Location SourceLocation(ISymbol symbol) =>
            symbol.Locations.FirstOrDefault(location => location.IsInSource) ?? Location.None;
    }
}
