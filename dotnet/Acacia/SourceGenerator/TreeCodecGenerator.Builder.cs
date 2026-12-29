using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        /// <summary>
        /// Builds the object models of one compilation: every root, every class or struct its
        /// fields reach by value, and every <c>[Reference]</c> implementation, then marks the
        /// ones a field problem leaves without a codec.
        /// </summary>
        internal sealed partial class ModelBuilder
        {
            private readonly Compilation _compilation;
            private readonly BehaviourRegistrationGenerator.TreeReferenceModel _references;
            private readonly Dictionary<INamedTypeSymbol, ObjectModel> _objects = new Dictionary<
                INamedTypeSymbol,
                ObjectModel
            >(SymbolEqualityComparer.Default);
            private readonly Dictionary<string, Shape> _shapes = new Dictionary<string, Shape>(StringComparer.Ordinal);
            private readonly Queue<ObjectModel> _pending = new Queue<ObjectModel>();

            public ModelBuilder(Compilation compilation)
            {
                _compilation = compilation;
                _references = new BehaviourRegistrationGenerator.TreeReferenceModel(compilation);
            }

            /// <summary>Every object found, with a codec or not.</summary>
            public IEnumerable<ObjectModel> Objects => _objects.Values;

            /// <summary>
            /// The roots of the compilation: its data assets and its <c>[Serializable]</c> classes and structs.
            /// </summary>
            public List<ObjectModel> AddRoots()
            {
                var roots = new List<ObjectModel>();
                foreach (
                    INamedTypeSymbol type in BehaviourRegistrationGenerator.TreeReferenceModel.CompilationTypes(
                        _compilation
                    )
                )
                {
                    if (!IsRootCandidate(type))
                        continue;
                    if (AddWindowRoot(type, roots))
                        continue;
                    if (AddImporterRoot(type, roots))
                        continue;
                    bool dataAsset =
                        type.TypeKind == TypeKind.Class && GeneratorTypes.InheritsFrom(type, "AcaciaDataAsset");
                    if (
                        !dataAsset
                        && (
                            !GeneratorTypes.HasSerializableAttribute(type)
                            || GeneratorTypes.InheritsFrom(type, "Component")
                        )
                    )
                    {
                        continue;
                    }
                    roots.Add(Object(type, dataAsset));
                }
                return roots;
            }

            /// <summary>Collects the fields of every object found so far, and of the objects they reach.</summary>
            public void Complete()
            {
                while (_pending.Count > 0)
                {
                    ObjectModel model = _pending.Dequeue();
                    if (model.Problem == null)
                        CollectFields(model);
                }
            }

            /// <summary>
            /// Marks every object that has a field without a codec, until nothing changes, and
            /// returns the objects with codecs ordered by canonical name.
            /// </summary>
            public List<ObjectModel> Resolve()
            {
                bool changed = true;
                while (changed)
                {
                    changed = false;
                    foreach (ObjectModel model in _objects.Values)
                    {
                        if (model.Problem != null)
                            continue;
                        FieldModel? shared = SharedKey(model);
                        if (shared != null)
                        {
                            model.Problem = new Problem(
                                model.Symbol.ToDisplayString(),
                                "two fields are stored under the key '" + shared.Key + "'",
                                shared.Symbol
                            );
                            changed = true;
                            continue;
                        }
                        foreach (FieldModel field in model.Fields)
                        {
                            Problem? problem = ProblemOf(field.Shape);
                            if (problem == null)
                                continue;
                            model.Problem = problem.Under(field.Symbol);
                            changed = true;
                            break;
                        }
                    }
                }
                List<ObjectModel> supported = _objects
                    .Values.Where(model => model.Problem == null)
                    .OrderBy(model => model.Canonical, StringComparer.Ordinal)
                    .ToList();
                for (int index = 0; index < supported.Count; index++)
                    supported[index].Index = index;
                return supported;
            }

            private static bool IsRootCandidate(INamedTypeSymbol type)
            {
                if (type.TypeKind != TypeKind.Class && type.TypeKind != TypeKind.Struct)
                    return false;
                if (type.IsAbstract || type.IsStatic || type.IsFileLocal)
                    return false;
                for (INamedTypeSymbol? current = type; current != null; current = current.ContainingType)
                {
                    if (current.TypeParameters.Length > 0)
                        return false;
                }
                return true;
            }

            private ObjectModel Object(INamedTypeSymbol type, bool dataAsset)
            {
                if (_objects.TryGetValue(type, out ObjectModel? existing))
                    return existing;
                var model = new ObjectModel(
                    type,
                    type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                    type.CanonicalName(),
                    type.TypeKind == TypeKind.Class,
                    SymbolEqualityComparer.Default.Equals(
                        type.OriginalDefinition.ContainingAssembly,
                        _compilation.Assembly
                    ),
                    dataAsset
                );
                model.Problem = ObjectProblem(type, dataAsset);
                _objects.Add(type, model);
                _pending.Enqueue(model);
                return model;
            }

            /// <summary>The later of two fields of <paramref name="model"/> whose names share a key, or null.</summary>
            private static FieldModel? SharedKey(ObjectModel model)
            {
                var keys = new HashSet<string>(StringComparer.Ordinal);
                return model.Fields.FirstOrDefault(field => !keys.Add(field.Key));
            }

            private Problem? ObjectProblem(INamedTypeSymbol type, bool dataAsset)
            {
                string name = type.ToDisplayString();
                if (!IsAccessible(type))
                    return new Problem(name, "generated code cannot name the type");
                if (type.IsRefLikeType || type.IsAbstract || type.IsStatic)
                    return new Problem(name, "a ref struct, abstract or static type has no codec");
                if (!dataAsset && !GeneratorTypes.HasSerializableAttribute(type))
                    return new Problem(name, "a class or struct stored by value must be [Serializable]");
                if (!HasConstructor(type))
                    return new Problem(name, "the type needs an accessible parameterless constructor");
                return null;
            }

            private bool HasConstructor(INamedTypeSymbol type)
            {
                if (!type.IsValueType)
                    return GeneratorTypes.HasCallableParameterlessConstructor(type, _compilation);
                foreach (IMethodSymbol constructor in type.InstanceConstructors)
                {
                    if (
                        constructor.Parameters.Length == 0
                        && !constructor.IsImplicitlyDeclared
                        && !_compilation.IsSymbolAccessibleWithin(constructor, _compilation.Assembly)
                    )
                    {
                        return false;
                    }
                }
                return true;
            }

            private void CollectFields(ObjectModel model)
            {
                INamedTypeSymbol type = model.Symbol;
                Func<INamedTypeSymbol, bool>? stopAt = model.DataAsset
                    ? current => GeneratorTypes.IsExactEngineType(current, "AcaciaDataAsset")
                    : WindowStop(type) ?? ImporterStop(type);
                List<IFieldSymbol> fields = GeneratorFields.Collect(type, _compilation.Assembly, stopAt);
                fields.Sort((left, right) => CompareUtf8(FieldModel.KeyOf(left.Name), FieldModel.KeyOf(right.Name)));
                foreach (IFieldSymbol field in fields)
                {
                    bool needsAccessor = !_compilation.IsSymbolAccessibleWithin(field, _compilation.Assembly);
                    if (needsAccessor && IsNestedInGeneric(field.ContainingType))
                    {
                        model.Problem = new Problem(
                            field.Type.ToDisplayString(),
                            "a non-public field of a type nested in a generic type cannot be reached",
                            field
                        );
                        return;
                    }
                    string? ownerCast =
                        !needsAccessor && GeneratorFields.FindHidingField(type, field) != null
                            ? field.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                            : null;
                    Shape shape = BehaviourRegistrationGenerator.TreeReferenceModel.IsReference(field)
                        ? ReferenceFieldShape(field)
                        : ValueShape(field.Type);
                    model.Fields.Add(new FieldModel(field, shape, ownerCast, needsAccessor));
                }
            }

            private static bool IsNestedInGeneric(INamedTypeSymbol type)
            {
                for (INamedTypeSymbol? current = type.ContainingType; current != null; current = current.ContainingType)
                {
                    if (current.TypeParameters.Length > 0)
                        return true;
                }
                return false;
            }

            private Shape ValueShape(ITypeSymbol type)
            {
                string code = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                if (!IsAccessible(type))
                    return Unsupported(type, "generated code cannot name the type");
                Shape? leaf = TreeLeaves.Of(type, code);
                if (leaf != null)
                    return leaf;
                if (type is IArrayTypeSymbol array)
                {
                    if (array.Rank != 1)
                        return Unsupported(type, "only one-dimensional arrays are supported");
                    return Sequence(ShapeKind.Array, type, array.ElementType);
                }
                if (type is not INamedTypeSymbol named)
                    return Unsupported(type, "the type has no tree encoding");
                if (named.OriginalDefinition.SpecialType == SpecialType.System_Nullable_T)
                    return Cached(Shape.Collection(ShapeKind.Nullable, code, ValueShape(named.TypeArguments[0])));
                if (GeneratorTypes.IsListType(named, out ITypeSymbol? listElement))
                    return Sequence(ShapeKind.List, type, listElement!);
                if (GeneratorTypes.IsHashSetType(named, out ITypeSymbol? setElement))
                {
                    if (TreeLeaves.KeyKindOf(setElement!) == null)
                        return Unsupported(type, "a set holds strings, enums or integers");
                    return Cached(Shape.Collection(ShapeKind.Set, code, ValueShape(setElement!)));
                }
                if (GeneratorTypes.IsDictionaryType(named, out ITypeSymbol? keyType, out ITypeSymbol? valueType))
                    return DictionaryShape(named, keyType!, ValueShape(valueType!));
                if (named.TypeKind != TypeKind.Class && named.TypeKind != TypeKind.Struct)
                    return Unsupported(type, "the type has no tree encoding");
                if (named.SpecialType == SpecialType.System_Object || named.TypeKind == TypeKind.Delegate)
                    return Unsupported(type, "the type has no tree encoding");
                if (
                    GeneratorTypes.InheritsFrom(named, "AcaciaDataAsset")
                    || GeneratorTypes.InheritsFrom(named, "Component")
                )
                    return Unsupported(type, "an asset or component is stored by reference, not by value");
                if (IsWindow(named))
                    return WindowValue(type);
                if (IsImporter(named))
                    return ImporterValue(type);
                return Cached(Shape.ForObject(Object(named, dataAsset: false)));
            }

            private Shape Sequence(ShapeKind kind, ITypeSymbol type, ITypeSymbol element)
            {
                if (element is IArrayTypeSymbol || GeneratorTypes.IsListType(element, out _))
                    return Unsupported(type, "an array or list directly inside an array or list is not supported");
                string code = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                return Cached(Shape.Collection(kind, code, ValueShape(element)));
            }

            private Shape DictionaryShape(INamedTypeSymbol type, ITypeSymbol keyType, Shape value)
            {
                KeyKind? keys = TreeLeaves.KeyKindOf(keyType);
                if (keys == null)
                    return Unsupported(type, "a dictionary key is a string, an enum or an integer");
                return Cached(
                    Shape.Dictionary(
                        type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        keys.Value,
                        keyType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        TreeLeaves.FormerMembers(keyType),
                        value
                    )
                );
            }

            /// <summary>
            /// A <c>[Reference]</c> field: a reference, or an array, list, set or dictionary of
            /// references, whose base the reference model resolves to its implementations.
            /// </summary>
            private Shape ReferenceFieldShape(IFieldSymbol field)
            {
                ITypeSymbol type = field.Type;
                if (!IsAccessible(type))
                    return Unsupported(type, "generated code cannot name the type");
                if (!_references.TryAnalyze(field, out List<INamedTypeSymbol> implementers, out string? unclosed))
                    return Unsupported(type, "the [Reference] field is not supported; see the [Reference] diagnostics");
                if (unclosed != null)
                    return Unsupported(type, unclosed);
                ITypeSymbol role = RoleOf(type);
                var models = implementers.Select(implementer => Object(implementer, dataAsset: false)).ToList();
                Shape reference = Cached(
                    Shape.Reference(
                        role.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        role.CanonicalName(),
                        models
                    )
                );
                string code = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                if (type is IArrayTypeSymbol)
                    return Cached(Shape.Collection(ShapeKind.Array, code, reference));
                if (GeneratorTypes.IsListType(type, out _))
                    return Cached(Shape.Collection(ShapeKind.List, code, reference));
                if (GeneratorTypes.IsHashSetType(type, out _))
                    return Cached(Shape.Collection(ShapeKind.Set, code, reference));
                if (GeneratorTypes.IsDictionaryType(type, out ITypeSymbol? keyType, out _))
                    return DictionaryShape((INamedTypeSymbol)type, keyType!, reference);
                return reference;
            }

            internal static ITypeSymbol RoleOf(ITypeSymbol type)
            {
                if (type is IArrayTypeSymbol array)
                    return array.ElementType;
                if (
                    GeneratorTypes.IsListType(type, out ITypeSymbol? element)
                    || GeneratorTypes.IsHashSetType(type, out element)
                )
                    return element!;
                if (GeneratorTypes.IsDictionaryType(type, out _, out ITypeSymbol? value))
                    return value!;
                return type;
            }

            private Shape Cached(Shape shape)
            {
                if (_shapes.TryGetValue(shape.Key, out Shape? existing))
                    return existing;
                _shapes.Add(shape.Key, shape);
                return shape;
            }

            private static Shape Unsupported(ITypeSymbol type, string detail) =>
                Shape.Unsupported(
                    type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                    new Problem(type.ToDisplayString(), detail)
                );

            private static Problem? ProblemOf(Shape shape)
            {
                if (shape.Problem != null)
                    return shape.Problem;
                if (shape.Object?.Problem != null)
                    return shape.Object.Problem;
                foreach (ObjectModel implementer in shape.Implementers)
                {
                    if (implementer.Problem != null)
                        return implementer.Problem;
                }
                return shape.Element == null ? null : ProblemOf(shape.Element);
            }

            /// <summary>
            /// True when generated code at the top level of the compilation can name <paramref name="type"/>.
            /// </summary>
            private bool IsAccessible(ITypeSymbol type)
            {
                switch (type)
                {
                    case IArrayTypeSymbol array:
                        return IsAccessible(array.ElementType);
                    case INamedTypeSymbol named:
                        if (
                            named.IsFileLocal
                            || !_compilation.IsSymbolAccessibleWithin(named.OriginalDefinition, _compilation.Assembly)
                        )
                            return false;
                        for (INamedTypeSymbol? current = named; current != null; current = current.ContainingType)
                        {
                            foreach (ITypeSymbol argument in current.TypeArguments)
                            {
                                if (!IsAccessible(argument))
                                    return false;
                            }
                        }
                        return true;
                    default:
                        return false;
                }
            }
        }

        /// <summary>Orders names by their UTF-8 bytes, the order <c>AVAL</c> keys are written in.</summary>
        internal static int CompareUtf8(string left, string right)
        {
            byte[] a = Encoding.UTF8.GetBytes(left);
            byte[] b = Encoding.UTF8.GetBytes(right);
            int length = Math.Min(a.Length, b.Length);
            for (int index = 0; index < length; index++)
            {
                if (a[index] != b[index])
                    return a[index].CompareTo(b[index]);
            }
            return a.Length.CompareTo(b.Length);
        }
    }
}
