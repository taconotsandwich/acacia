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
                string? source = Generate(compilation);
                if (source != null)
                    spc.AddSource(HintName, SourceText.From(source, Encoding.UTF8));
            });
        }

        /// <summary>The codecs of <paramref name="compilation"/>, or null when it has none or does not reference the engine.</summary>
        internal static string? Generate(Compilation compilation)
        {
            if (compilation.GetTypeByMetadataName("Acacia.Engine.Serialization.TreeSerializer") == null)
                return null;
            var builder = new ModelBuilder(compilation);
            builder.AddRoots();
            builder.Complete();
            List<ObjectModel> objects = builder.Resolve();
            return objects.Count == 0 ? null : new Emitter().Emit(objects);
        }
    }
}
