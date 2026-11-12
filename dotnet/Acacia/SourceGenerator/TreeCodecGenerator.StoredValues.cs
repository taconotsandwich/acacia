using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        /// <summary>
        /// A call that may be <c>StoredFields.TryGet</c>: a member access named <c>TryGet</c>,
        /// with or without type arguments.
        /// </summary>
        private static bool IsTryGetCall(SyntaxNode node) =>
            node is InvocationExpressionSyntax { Expression: MemberAccessExpressionSyntax { Name: { Identifier: { ValueText: "TryGet" } } } };

        /// <summary>
        /// The type a <c>StoredFields.TryGet&lt;T&gt;</c> call reads, or null for another call
        /// or a type argument that names a type parameter, which no reader can be generated for.
        /// </summary>
        private static ITypeSymbol? StoredValueType(GeneratorSyntaxContext context, CancellationToken cancellation)
        {
            if (context.SemanticModel.GetSymbolInfo(context.Node, cancellation).Symbol is not IMethodSymbol method ||
                method.TypeArguments.Length != 1 ||
                !GeneratorTypes.IsExactEngineType(method.ContainingType, "StoredFields"))
            {
                return null;
            }
            ITypeSymbol type = method.TypeArguments[0];
            return IsClosed(type) ? type : null;
        }

        private static bool IsClosed(ITypeSymbol type)
        {
            switch (type)
            {
                case ITypeParameterSymbol:
                    return false;
                case IArrayTypeSymbol array:
                    return IsClosed(array.ElementType);
                case INamedTypeSymbol named:
                    for (INamedTypeSymbol? current = named; current != null; current = current.ContainingType)
                    {
                        if (current.TypeArguments.Any(argument => !IsClosed(argument)))
                            return false;
                    }
                    return true;
                default:
                    return false;
            }
        }

        internal sealed partial class ModelBuilder
        {
            private readonly Dictionary<string, Shape> _storedValues = new Dictionary<string, Shape>(StringComparer.Ordinal);

            /// <summary>The shape of each type a <c>StoredFields.TryGet</c> call reads, and the objects it reaches.</summary>
            public void AddStoredValues(IEnumerable<ITypeSymbol> types)
            {
                foreach (ITypeSymbol type in types)
                {
                    Shape shape = ValueShape(type);
                    if (!_storedValues.ContainsKey(shape.Code))
                        _storedValues.Add(shape.Code, shape);
                }
            }

            /// <summary>
            /// The stored-value shapes with a codec, by code. One without (a type no tree field
            /// can hold) gets no reader, and its <c>TryGet</c> call fails when it runs.
            /// </summary>
            public List<Shape> StoredValues() =>
                _storedValues
                    .Where(entry => ProblemOf(entry.Value) == null)
                    .OrderBy(entry => entry.Key, StringComparer.Ordinal)
                    .Select(entry => entry.Value)
                    .ToList();
        }

        internal sealed partial class Emitter
        {
            /// <summary>
            /// <c>S</c>: the reader of each type a <c>StoredFields.TryGet</c> call in this
            /// compilation reads, which every <c>Upgrade</c> call here hands its stored fields.
            /// </summary>
            private void EmitStoredValueReaders(List<Shape> shapes)
            {
                _sb.AppendLine();
                _sb.Append("        private static readonly StoredValueReaders S = new StoredValueReaders()");
                foreach (Shape shape in shapes)
                {
                    _sb.AppendLine();
                    _sb.Append("            .Add<").Append(shape.Code).Append(">(static (object v, TreeReader r) => ")
                        .Append(Read(shape, "v", Fresh(shape))).Append(')');
                }
                _sb.AppendLine(";");
            }
        }
    }
}
