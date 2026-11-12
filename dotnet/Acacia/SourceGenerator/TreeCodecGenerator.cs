// Roslyn incremental source generator that emits one value-tree write/read pair per
// [Serializable] class or struct, data asset, closed generic and foreign type reached by
// their fields, and registers each pair with TreeSerializer.

using System.Collections.Generic;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public partial class TreeCodecGenerator : IIncrementalGenerator
    {
        internal const string HintName = "TreeCodecs.g.cs";

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            context.RegisterSourceOutput(context.CompilationProvider, static (spc, compilation) =>
            {
                var diagnostics = new List<Diagnostic>();
                string? source = Generate(compilation, diagnostics);
                foreach (Diagnostic diagnostic in diagnostics)
                    spc.ReportDiagnostic(diagnostic);
                if (source != null)
                    spc.AddSource(HintName, SourceText.From(source, Encoding.UTF8));
            });
        }

        /// <summary>
        /// The codecs of <paramref name="compilation"/>, or null when it has none or does not
        /// reference the engine; adds an error to <paramref name="diagnostics"/> for each data
        /// asset without a codec.
        /// </summary>
        internal static string? Generate(Compilation compilation, List<Diagnostic> diagnostics)
        {
            if (compilation.GetTypeByMetadataName("Acacia.Engine.Serialization.TreeSerializer") == null)
                return null;
            var builder = new ModelBuilder(compilation);
            builder.AddRoots();
            builder.AddScriptRoots();
            builder.Complete();
            List<ObjectModel> objects = builder.Resolve();
            diagnostics.AddRange(DataAssetDiagnostics(builder.Objects));
            diagnostics.AddRange(DataAssetReferenceDiagnostics(builder.Objects));
            diagnostics.AddRange(WindowDiagnostics(builder.Objects));
            return objects.Count == 0 ? null : new Emitter().Emit(objects);
        }
    }
}
