// The editor extensions found by base class rather than by attribute: the
// BuildProcessor and AssetPostprocessor subclasses, listed in the order they
// run, each with a factory, so the editor never scans an assembly to find
// them.

using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private const string BuildProcessorType = EditorNamespace + ".Build.BuildProcessor";
        private const string AssetPostprocessorType = EditorNamespace + ".Assets.AssetPostprocessor";

        private sealed class EditorProcessorModel : EditorDeclarationModel
        {
            public EditorProcessorModel(int order, string typeName, string codeName)
            {
                Order = order;
                TypeName = typeName;
                CodeName = codeName;
            }

            public int Order { get; }
            public string TypeName { get; }
            public string CodeName { get; }
        }

        // A processor runs only if the generated code can create it, so a
        // concrete subclass it cannot name or construct is an error rather
        // than one that silently never runs. An abstract one is a base for
        // others and is not listed.
        private static void AddEditorProcessor(
            Compilation compilation,
            EditorDeclarationScan scan,
            List<EditorProcessorModel> processors,
            INamedTypeSymbol type,
            string label
        )
        {
            if (type.IsAbstract)
                return;

            bool creatable =
                !IsInGenericType(type)
                && compilation.IsSymbolAccessibleWithin(type, compilation.Assembly)
                && GeneratorTypes.HasCallableParameterlessConstructor(type, compilation);
            if (!creatable)
            {
                ReportEditorDeclaration(
                    scan,
                    type,
                    $"{label} '{type.ToDisplayString()}' must be a non-generic type its assembly can reach, "
                        + "with a parameterless constructor it can call, so the editor can create it."
                );
                return;
            }

            processors.Add(
                scan.Owned(
                    new EditorProcessorModel(
                        ExecutionOrder(type) ?? 0,
                        MetadataFullName(type),
                        type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    ),
                    type
                )
            );
        }

        // The run order: [ExecutionOrder] on the class, then type full name,
        // ordinal.
        private static void SortEditorProcessors(List<EditorProcessorModel> processors) =>
            processors.Sort(
                (left, right) =>
                {
                    int byOrder = left.Order.CompareTo(right.Order);
                    return byOrder != 0 ? byOrder : string.CompareOrdinal(left.TypeName, right.TypeName);
                }
            );

        private static void AppendEditorProcessors(StringBuilder sb, EditorDeclarationScan scan)
        {
            AppendEditorProcessors(sb, "BuildProcessor", scan.BuildProcessors);
            AppendEditorProcessors(sb, "AssetPostprocessor", scan.AssetPostprocessors);
        }

        private static void AppendEditorProcessors(
            StringBuilder sb,
            string entry,
            List<EditorProcessorModel> processors
        )
        {
            foreach (EditorProcessorModel processor in processors)
            {
                sb.Append(TableCall(processor))
                    .Append(entry)
                    .Append("(typeof(")
                    .Append(processor.CodeName)
                    .Append("), ")
                    .Append(processor.Order.ToString(CultureInfo.InvariantCulture))
                    .Append(", static () => new ")
                    .Append(processor.CodeName)
                    .AppendLine("());");
            }
        }
    }
}
