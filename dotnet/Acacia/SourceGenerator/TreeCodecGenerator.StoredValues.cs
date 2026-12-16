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
            node
                is InvocationExpressionSyntax
                {
                    Expression: MemberAccessExpressionSyntax { Name: { Identifier: { ValueText: "TryGet" } } }
                };

        /// <summary>
        /// The type a <c>StoredFields.TryGet&lt;T&gt;</c> call reads, or null for another call
        /// or a type argument that names a type parameter, which no reader can be generated for.
        /// </summary>
        private static ITypeSymbol? StoredValueType(GeneratorSyntaxContext context, CancellationToken cancellation)
        {
            if (
                context.SemanticModel.GetSymbolInfo(context.Node, cancellation).Symbol is not IMethodSymbol method
                || method.TypeArguments.Length != 1
                || !GeneratorTypes.IsExactEngineType(method.ContainingType, "StoredFields")
            )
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

        /// <summary>
        /// How a type a <c>StoredFields.TryGet</c> call reads is read: by <see cref="Value"/>, as a
        /// <c>[Reference]</c> object, or as whichever of the two its node holds.
        /// </summary>
        internal sealed class StoredValue
        {
            public StoredValue(string code, Shape? value, Shape? reference)
            {
                Code = code;
                Value = value;
                Reference = reference;
            }

            public string Code { get; }

            public Shape? Value { get; }

            public Shape? Reference { get; }
        }

        internal sealed partial class ModelBuilder
        {
            private readonly Dictionary<string, KeyValuePair<ITypeSymbol, Shape>> _storedValues = new Dictionary<
                string,
                KeyValuePair<ITypeSymbol, Shape>
            >(StringComparer.Ordinal);

            /// <summary>
            /// The shape of each type a <c>StoredFields.TryGet</c> call reads, and the objects it reaches.
            /// </summary>
            public void AddStoredValues(IEnumerable<ITypeSymbol> types)
            {
                foreach (ITypeSymbol type in types)
                {
                    Shape shape = ValueShape(type);
                    if (!_storedValues.ContainsKey(shape.Code))
                        _storedValues.Add(shape.Code, new KeyValuePair<ITypeSymbol, Shape>(type, shape));
                }
            }

            /// <summary>
            /// The stored values with a reader, by code. One with neither a codec nor a
            /// <c>[Reference]</c> implementation (a type no tree field can hold) gets no reader,
            /// and its <c>TryGet</c> call fails when it runs.
            /// </summary>
            public List<StoredValue> StoredValues()
            {
                var values = new List<StoredValue>();
                foreach (
                    KeyValuePair<string, KeyValuePair<ITypeSymbol, Shape>> entry in _storedValues.OrderBy(
                        entry => entry.Key,
                        StringComparer.Ordinal
                    )
                )
                {
                    Shape shape = entry.Value.Value;
                    Shape? value = ProblemOf(shape) == null ? shape : null;
                    Shape? reference = StoredReference(entry.Value.Key, shape);
                    if (value != null || reference != null)
                        values.Add(new StoredValue(entry.Key, value, reference));
                }
                return values;
            }

            /// <summary>
            /// The <c>[Reference]</c> shape of a stored class or interface, which a removed
            /// <c>[Reference]</c> field may have held: the shape of the fields that hold that base,
            /// or else one over every implementation a <c>[Reference]</c> field holds that converts
            /// to it. Null for any other type, or when no such implementation has a codec.
            /// </summary>
            private Shape? StoredReference(ITypeSymbol type, Shape value)
            {
                bool byValue =
                    value.Kind == ShapeKind.Object || (value.Kind == ShapeKind.Leaf && value.Problem != null);
                if (
                    type is not INamedTypeSymbol { TypeKind: TypeKind.Class or TypeKind.Interface }
                    || !byValue
                    || !IsAccessible(type)
                )
                    return null;
                if (_shapes.TryGetValue("r:" + value.Code, out Shape? own))
                    return ProblemOf(own) == null ? own : null;
                List<ObjectModel> implementers = _shapes
                    .Values.Where(shape => shape.Kind == ShapeKind.Reference)
                    .SelectMany(shape => shape.Implementers)
                    .Where(model => model.Problem == null && Converts(model.Symbol, type))
                    .Distinct()
                    .OrderBy(model => model.Canonical, StringComparer.Ordinal)
                    .ToList();
                return implementers.Count == 0
                    ? null
                    : Cached(Shape.Reference(value.Code, type.CanonicalName(), implementers));
            }

            private bool Converts(ITypeSymbol from, ITypeSymbol to)
            {
                Microsoft.CodeAnalysis.Operations.CommonConversion conversion = _compilation.ClassifyCommonConversion(
                    from,
                    to
                );
                return conversion.IsIdentity || (conversion.IsImplicit && conversion.IsReference);
            }
        }

        internal sealed partial class Emitter
        {
            /// <summary>
            /// <c>S</c>: the reader of each type a <c>StoredFields.TryGet</c> call in this
            /// compilation reads, which every <c>Upgrade</c> call here hands its stored fields. A
            /// type stored either by value or as a <c>[Reference]</c> reads the one its node holds.
            /// </summary>
            private void EmitStoredValueReaders(List<StoredValue> values)
            {
                _sb.AppendLine();
                _sb.Append(
                    "        private static readonly "
                        + StoredValueReadersType
                        + " S = new "
                        + StoredValueReadersType
                        + "()"
                );
                foreach (StoredValue stored in values)
                {
                    string? value = stored.Value == null ? null : Read(stored.Value, "v", Fresh(stored.Value));
                    string? reference =
                        stored.Reference == null ? null : Read(stored.Reference, "v", Fresh(stored.Reference));
                    string read =
                        value == null ? reference!
                        : reference == null ? value
                        : "r.IsReference(v) ? " + reference + " : " + value;
                    _sb.AppendLine();
                    _sb.Append("            .Add<")
                        .Append(stored.Code)
                        .Append(">(static (object v, " + TreeReaderType + " r) => ")
                        .Append(read)
                        .Append(')');
                }
                _sb.AppendLine(";");
            }
        }
    }
}
