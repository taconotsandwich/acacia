using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        internal enum ShapeKind
        {
            Leaf,
            Object,
            Reference,
            Array,
            List,
            Set,
            Dictionary,
            Nullable,
        }

        internal enum KeyKind
        {
            String,
            Enum,
            Integer,
            UInt64,
        }

        internal enum ProblemKind
        {
            /// <summary>The type has no tree encoding.</summary>
            UnsupportedType,

            /// <summary>Generated code cannot name the type.</summary>
            InaccessibleType,

            /// <summary>A by-value class or struct without <c>[Serializable]</c>.</summary>
            NeedsSerializable,
        }

        /// <summary>Why a type or field has no codec: what is wrong, with which type, at which field path.</summary>
        internal sealed class Problem
        {
            public Problem(ProblemKind kind, string type, string detail, IFieldSymbol? field = null)
            {
                Kind = kind;
                Type = type;
                Detail = detail;
                Field = field;
                Path = field?.Name ?? string.Empty;
            }

            private Problem(Problem inner, IFieldSymbol field)
            {
                Kind = inner.Kind;
                Type = inner.Type;
                Detail = inner.Detail;
                Field = field;
                Path = inner.Path.Length == 0 ? field.Name : field.Name + "." + inner.Path;
            }

            public ProblemKind Kind { get; }

            /// <summary>The offending type, as C# displays it.</summary>
            public string Type { get; }

            public string Detail { get; }

            /// <summary>The field path from the object that has the problem, empty for the object itself.</summary>
            public string Path { get; }

            /// <summary>The first field of <see cref="Path"/>, where a diagnostic points; null for the object itself.</summary>
            public IFieldSymbol? Field { get; }

            /// <summary>This problem seen from the field <paramref name="field"/> that leads to it.</summary>
            public Problem Under(IFieldSymbol field) => new Problem(this, field);

            /// <summary>The problem as a sentence: the bare detail for the object itself, else the field path and type.</summary>
            public string Describe() =>
                Path.Length == 0 ? Detail : "field '" + Path + "' uses '" + Type + "' (" + Detail + ")";
        }

        /// <summary>
        /// How one field type is written and read. Leaves are a pair of expression templates
        /// (<c>{0}</c> is the value or the tree node); every other shape gets a write and a
        /// read helper of its own.
        /// </summary>
        internal sealed class Shape
        {
            private Shape(ShapeKind kind, string code, string key)
            {
                Kind = kind;
                Code = code;
                Key = key;
            }

            public ShapeKind Kind { get; }

            /// <summary>The C# type, <c>global::</c>-qualified.</summary>
            public string Code { get; }

            /// <summary>Identifies the shape, so equal shapes share one helper pair.</summary>
            public string Key { get; }

            public string ReadTemplate { get; private set; } = string.Empty;

            public string WriteTemplate { get; private set; } = string.Empty;

            /// <summary>The element of an array, list or set, the value of a dictionary, or the inner type of a nullable.</summary>
            public Shape? Element { get; private set; }

            public KeyKind Keys { get; private set; }

            /// <summary>The C# type of a dictionary key.</summary>
            public string KeyCode { get; private set; } = string.Empty;

            /// <summary>
            /// An enum leaf's old member names, each followed by the member's current name;
            /// empty when no member has <c>[FormerlyNamed]</c>.
            /// </summary>
            public string[] FormerMembers { get; private set; } = new string[0];

            /// <summary>The <see cref="FormerMembers"/> of an enum dictionary key.</summary>
            public string[] KeyFormerMembers { get; private set; } = new string[0];

            /// <summary>The by-value class or struct.</summary>
            public ObjectModel? Object { get; private set; }

            /// <summary>The canonical name of a <c>[Reference]</c> base.</summary>
            public string Contract { get; private set; } = string.Empty;

            /// <summary>The concrete types a <c>[Reference]</c> value can hold.</summary>
            public IReadOnlyList<ObjectModel> Implementers { get; private set; } = new ObjectModel[0];

            /// <summary>The problem of this shape itself, not counting the objects it leads to.</summary>
            public Problem? Problem { get; private set; }

            /// <summary>A by-value struct: a new element starts as <c>new T()</c>, so its initializers run.</summary>
            public bool IsStruct { get; private set; }

            public static Shape Leaf(string code, string read, string write) =>
                new Shape(ShapeKind.Leaf, code, code) { ReadTemplate = read, WriteTemplate = write };

            /// <summary>An enum leaf with renamed members: <c>{1}</c> in its read template is the table of <paramref name="formerMembers"/>.</summary>
            public static Shape EnumLeaf(string code, string[] formerMembers) =>
                new Shape(ShapeKind.Leaf, code, code)
                {
                    ReadTemplate = "TreeReader.EnumOf<" + code + ">({0}, {1})",
                    WriteTemplate = "TreeWriter.OfEnum({0})",
                    FormerMembers = formerMembers,
                };

            public static Shape Unsupported(string code, Problem problem) =>
                new Shape(ShapeKind.Leaf, code, "!" + code) { Problem = problem };

            public static Shape ForObject(ObjectModel model) =>
                new Shape(ShapeKind.Object, model.Code, "o:" + model.Code) { Object = model, IsStruct = !model.IsClass };

            public static Shape Reference(string code, string contract, IReadOnlyList<ObjectModel> implementers) =>
                new Shape(ShapeKind.Reference, code, "r:" + code) { Contract = contract, Implementers = implementers };

            public static Shape Collection(ShapeKind kind, string code, Shape element) =>
                new Shape(kind, code, KindPrefix(kind) + code + "|" + element.Key) { Element = element };

            public static Shape Dictionary(string code, KeyKind keys, string keyCode, string[] keyFormerMembers, Shape value) =>
                new Shape(ShapeKind.Dictionary, code, "d:" + code + "|" + value.Key)
                {
                    Element = value,
                    Keys = keys,
                    KeyCode = keyCode,
                    KeyFormerMembers = keyFormerMembers,
                };

            private static string KindPrefix(ShapeKind kind)
            {
                switch (kind)
                {
                    case ShapeKind.Array: return "a:";
                    case ShapeKind.List: return "l:";
                    case ShapeKind.Set: return "s:";
                    default: return "n:";
                }
            }
        }

        /// <summary>A class or struct with a codec of its own: its fields in key order.</summary>
        internal sealed class ObjectModel
        {
            public ObjectModel(INamedTypeSymbol symbol, string code, string canonical, bool isClass, bool owned, bool dataAsset)
            {
                Symbol = symbol;
                Code = code;
                Canonical = canonical;
                IsClass = isClass;
                Owned = owned;
                DataAsset = dataAsset;
            }

            public INamedTypeSymbol Symbol { get; }

            public string Code { get; }

            public string Canonical { get; }

            public bool IsClass { get; }

            /// <summary>Declared by the compilation, so its codec sees every serialized field.</summary>
            public bool Owned { get; }

            public bool DataAsset { get; }

            /// <summary>
            /// Marked <c>[IgnoreUnknownKeys]</c> (or a base is): its file carries keys only
            /// native code reads, so its codec skips the unknown-key check.
            /// </summary>
            public bool IgnoreUnknownKeys =>
                IsIgnoreUnknownKeys(Symbol) || GeneratorTypes.InheritsFrom(Symbol, IsIgnoreUnknownKeys);

            private static bool IsIgnoreUnknownKeys(INamedTypeSymbol type) =>
                GeneratorTypes.HasAttribute(type, attribute =>
                    GeneratorTypes.IsEngineType(attribute, "Acacia.Engine.Serialization", "IgnoreUnknownKeysAttribute"));

            /// <summary>Implements <c>ISerializationCallbacks</c>, so its codec calls the hooks.</summary>
            public bool Callbacks =>
                Symbol.AllInterfaces.Any(type => GeneratorTypes.IsExactEngineType(type, "ISerializationCallbacks"));

            /// <summary>The <c>[Version]</c> of the type, 1 without one.</summary>
            public int Version => GeneratorTypes.VersionOf(Symbol);

            /// <summary>
            /// Implements <c>IUpgradable</c>, so its codec calls <c>Upgrade</c> and leaves unknown
            /// keys and unknown enum names to it.
            /// </summary>
            public bool Upgradable =>
                Symbol.AllInterfaces.Any(type => GeneratorTypes.IsExactEngineType(type, "IUpgradable"));

            /// <summary>Reads its stored <c>$version</c>: its version is not 1, or it upgrades.</summary>
            public bool Versioned => Version != 1 || Upgradable;

            public List<FieldModel> Fields { get; } = new List<FieldModel>();

            public Problem? Problem { get; set; }

            /// <summary>Position among the emitted objects, which names its methods.</summary>
            public int Index { get; set; } = -1;
        }

        /// <summary>One serialized field: its key, shape and how generated code reaches it.</summary>
        internal sealed class FieldModel
        {
            public FieldModel(IFieldSymbol symbol, Shape shape, string? ownerCast, bool needsAccessor)
            {
                Symbol = symbol;
                Shape = shape;
                OwnerCast = ownerCast;
                NeedsAccessor = needsAccessor;
            }

            public IFieldSymbol Symbol { get; }

            public string Name => Symbol.Name;

            /// <summary>The old names <c>[FormerlyNamed]</c> lists, whose stored keys fill the field when its own is not stored.</summary>
            public string[] FormerNames => GeneratorTypes.FormerNames(Symbol);

            public Shape Shape { get; }

            /// <summary>The declaring type to cast to when a derived field hides this one.</summary>
            public string? OwnerCast { get; }

            /// <summary>Generated code cannot name the field, so it goes through an <c>UnsafeAccessor</c>.</summary>
            public bool NeedsAccessor { get; }
        }
    }
}
