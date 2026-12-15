// Generated input frames as RPC parameters. The input generator emits a
// FixedStep frame per input map, but generators do not see each other's
// output, so a parameter typed as a frame does not bind in the compilation
// this generator is given. Discovery leaves such a parameter unclassified;
// here it is bound again in that compilation plus a stand-in for each frame
// the input assets generate. A frame takes the codec the input generator
// emits on it and its layout hash; any other type is unsupported (ACASER001).

using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator
    {
        /// <summary>The FixedStep frames the project's input assets generate.</summary>
        private static IncrementalValueProvider<List<InputFrameType>> InputFrameTypes(
            IncrementalGeneratorInitializationContext context
        )
        {
            IncrementalValueProvider<ImmutableArray<InputActionMapInfo?>> assets = context
                .AdditionalTextsProvider.Where(static file => file.Path.EndsWith(".acaciadata"))
                .Select(
                    static (file, ct) =>
                    {
                        string? text = file.GetText(ct)?.ToString();
                        return text == null ? null : InputActionsGenerator.ParseInputActionMap(file.Path, text);
                    }
                )
                .Collect();
            IncrementalValueProvider<string> projectNamespace = context.AnalyzerConfigOptionsProvider.Select(
                static (options, _) => GeneratorNaming.ProjectNamespace(options)
            );
            return assets
                .Combine(projectNamespace)
                .Select(static (input, _) => InputActionsGenerator.FrameTypes(input.Left, input.Right));
        }

        /// <summary>
        /// The scripts with every unclassified parameter bound: a frame
        /// parameter takes the frame's codec, and an RPC with a parameter of
        /// any other type leaves the RPC table with ACASER001.
        /// </summary>
        private static List<NetworkScriptInfo> ResolveInputFrames(
            List<NetworkScriptInfo> scripts,
            List<InputFrameType> frames,
            Compilation compilation
        )
        {
            var byName = new Dictionary<string, InputFrameType>(System.StringComparer.Ordinal);
            foreach (InputFrameType frame in frames)
            {
                if (!byName.ContainsKey(frame.CanonicalName))
                    byName[frame.CanonicalName] = frame;
            }

            Compilation? withFrames = null;
            var resolved = new List<NetworkScriptInfo>(scripts.Count);
            foreach (NetworkScriptInfo script in scripts)
            {
                if (script.RpcMethods.All(method => method.Parameters.All(p => p.Classification != null)))
                {
                    resolved.Add(script);
                    continue;
                }

                var methods = new List<RpcMethodInfo>();
                var violations = new List<RpcParamViolation>(script.RpcParamViolations);
                foreach (RpcMethodInfo method in script.RpcMethods)
                {
                    var parameters = new List<RpcParameterInfo>();
                    bool supported = true;
                    foreach (RpcParameterInfo parameter in method.Parameters)
                    {
                        if (parameter.Classification != null)
                        {
                            parameters.Add(parameter);
                            continue;
                        }

                        InputFrameType? frame = null;
                        if (byName.Count != 0)
                        {
                            withFrames ??= DeclareFrames(compilation, byName.Values);
                            frame = BindFrame(withFrames, parameter.TypeSyntax, byName);
                        }
                        if (frame == null)
                        {
                            // Every unsupported parameter is reported, not just the first.
                            supported = false;
                            violations.Add(
                                new RpcParamViolation(
                                    parameter.Name,
                                    method.MethodName,
                                    parameter.CodeType.Replace("global::", string.Empty),
                                    parameter.UnsupportedReason,
                                    parameter.Location
                                )
                            );
                            continue;
                        }

                        var classification = new NetWireType(
                            NetFieldKind.InputFrame,
                            frame.CodeName,
                            layoutHash: frame.LayoutHash
                        );
                        parameters.Add(
                            new RpcParameterInfo(
                                parameter.Name,
                                frame.CodeName,
                                classification,
                                string.Empty,
                                parameter.TypeSyntax,
                                parameter.Location
                            )
                        );
                    }
                    if (supported)
                        methods.Add(method.WithParameters(parameters));
                }
                resolved.Add(script.WithRpcMethods(methods, violations));
            }
            return resolved;
        }

        /// <summary>
        /// The compilation with a stand-in for each frame: an empty struct of
        /// the frame's name in a struct of its controls' name, which is all a
        /// parameter's type needs to bind.
        /// </summary>
        private static Compilation DeclareFrames(Compilation compilation, IEnumerable<InputFrameType> frames)
        {
            var source = new StringBuilder();
            foreach (var controls in frames.GroupBy(frame => (frame.Namespace, frame.Controls)))
            {
                source.AppendLine($"namespace {controls.Key.Namespace} {{ public struct {controls.Key.Controls} {{");
                foreach (InputFrameType frame in controls)
                    source.AppendLine($"    public struct {frame.Frame} {{ }}");
                source.AppendLine("} }");
            }
            var options = compilation.SyntaxTrees.FirstOrDefault()?.Options as CSharpParseOptions;
            return compilation.AddSyntaxTrees(CSharpSyntaxTree.ParseText(source.ToString(), options));
        }

        private static InputFrameType? BindFrame(
            Compilation withFrames,
            TypeSyntax? syntax,
            Dictionary<string, InputFrameType> byName
        )
        {
            if (syntax == null || !withFrames.ContainsSyntaxTree(syntax.SyntaxTree))
                return null;
            ITypeSymbol? type =
                withFrames.GetSemanticModel(syntax.SyntaxTree).GetSymbolInfo(syntax).Symbol as ITypeSymbol;
            if (type == null || type.TypeKind == TypeKind.Error)
                return null;
            return byName.TryGetValue(type.CanonicalName(), out InputFrameType? frame) ? frame : null;
        }
    }
}
