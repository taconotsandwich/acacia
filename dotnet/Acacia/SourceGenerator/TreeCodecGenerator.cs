// Roslyn incremental source generator that emits one value-tree write/read pair per
// [Serializable] class or struct, data asset, closed generic and foreign type reached by
// their fields, and registers each pair with TreeSerializer.

using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public partial class TreeCodecGenerator : IIncrementalGenerator
    {
        internal const string HintName = "TreeCodecs.g.cs";

        private const string TreeWriterType = "global::Acacia.Engine.CompilerServices.TreeWriter";
        private const string TreeReaderType = "global::Acacia.Engine.CompilerServices.TreeReader";
        private const string StoredValueReadersType = "global::Acacia.Engine.CompilerServices.StoredValueReaders";
        private const string DataValueReaderType = "global::Acacia.Engine.CompilerServices.DataValueReader";

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValueProvider<ImmutableArray<ITypeSymbol?>> storedValues = context
                .SyntaxProvider.CreateSyntaxProvider(
                    static (node, _) => IsTryGetCall(node),
                    static (ctx, cancellation) => StoredValueType(ctx, cancellation)
                )
                .Where(static type => type != null)
                .Collect();
            context.RegisterSourceOutput(context.CompilationProvider.Combine(storedValues), static (spc, input) =>
            {
                var diagnostics = new List<Diagnostic>();
                string? source = Generate(input.Left, input.Right.Select(type => type!), diagnostics);
                foreach (Diagnostic diagnostic in diagnostics)
                    spc.ReportDiagnostic(diagnostic);
                if (source != null)
                    spc.AddSource(HintName, SourceText.From(source, Encoding.UTF8));
            });
        }

        /// <summary>
        /// The codecs of <paramref name="compilation"/>, or null when it has none or does not
        /// reference the engine; adds an error to <paramref name="diagnostics"/> for each data
        /// asset or window without a codec, each version below 1 and each old name already in use.
        /// <paramref name="storedValues"/> are the types the compilation's
        /// <c>StoredFields.TryGet</c> calls read.
        /// </summary>
        internal static string? Generate(
            Compilation compilation,
            IEnumerable<ITypeSymbol> storedValues,
            List<Diagnostic> diagnostics
        )
        {
            if (compilation.GetTypeByMetadataName("Acacia.Engine.CompilerServices.TreeSerializer") == null)
                return null;
            var builder = new ModelBuilder(compilation);
            builder.AddRoots();
            builder.AddScriptRoots();
            builder.AddStoredValues(storedValues);
            builder.Complete();
            List<ObjectModel> objects = builder.Resolve();
            diagnostics.AddRange(DataAssetDiagnostics(builder.Objects));
            diagnostics.AddRange(DataAssetReferenceDiagnostics(builder.Objects));
            diagnostics.AddRange(WindowDiagnostics(builder.Objects));
            diagnostics.AddRange(VersionDiagnostics(builder.Objects));
            diagnostics.AddRange(FormerNameDiagnostics(compilation, builder.Objects));
            return objects.Count == 0 ? null : new Emitter().Emit(objects, builder.StoredValues());
        }
    }
}
