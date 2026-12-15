// How field and parameter types go on the wire. A type is classified once
// into a NetWireType: a primitive, math struct or engine type written inline, an array,
// List<T> or Nullable<T> of an element, a struct that implements
// INetSerializable and writes itself, or an enum or [Serializable] struct,
// closed generic ones included, that has its own codec in the generated
// NetworkCodecs class. A struct's fields come
// in declaration order through GeneratorFields, so a struct from another
// assembly contributes its public fields only. A struct may hold its own
// type, as a tree does, when the cycle passes through a list or array: the
// field shares the struct's codec, which then bounds how deep it nests. A
// nullable holds its value inline, so a cycle through nullables alone is
// rejected, as the compiler rejects it (CS0523) and a Rust peer's signature
// walk does. A type the wire cannot send classifies to null with the
// reason the diagnostic names.

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator
    {
        private const string ListInListReason =
            "a list directly inside a list cannot be sent; wrap the inner list in a [Serializable] struct";

        private const string ReferenceReason = "[Reference] fields cannot be sent";

        /// <summary>The deepest nesting of generic type arguments a sent struct may have.</summary>
        private const int MaxGenericDepth = 8;

        /// <summary>How one value goes on the wire.</summary>
        private sealed class NetWireType
        {
            public NetWireType(
                NetFieldKind kind,
                string codeType,
                NetWireType? element = null,
                NetStructCodec? structCodec = null,
                NetEnumCodec? enumCodec = null,
                ulong layoutHash = 0,
                string canonicalName = ""
            )
            {
                Kind = kind;
                CodeType = codeType;
                Element = element;
                Struct = structCodec;
                Enum = enumCodec;
                LayoutHash = layoutHash;
                CanonicalName = canonicalName;
            }

            public NetFieldKind Kind { get; }

            /// <summary>The type as generated code spells it.</summary>
            public string CodeType { get; }

            /// <summary>The element of an array, list or option.</summary>
            public NetWireType? Element { get; }

            /// <summary>The codec of a struct.</summary>
            public NetStructCodec? Struct { get; }

            /// <summary>The codec of an enum.</summary>
            public NetEnumCodec? Enum { get; }

            /// <summary>An input frame's layout hash, which joins the RPC signature.</summary>
            public ulong LayoutHash { get; }

            /// <summary>The canonical name of a hand-written codec's type, which joins the RPC signature.</summary>
            public string CanonicalName { get; }
        }

        /// <summary>The codec of one [Serializable] struct: its serialized fields in order.</summary>
        private sealed class NetStructCodec
        {
            public NetStructCodec(
                string canonicalName,
                string codeType,
                string accessorOwner,
                List<string> typeArguments
            )
            {
                CanonicalName = canonicalName;
                CodeType = codeType;
                Name = GeneratorNaming.Mangle(canonicalName);
                AccessorOwner = accessorOwner;
                TypeArguments = typeArguments;
            }

            public string CanonicalName { get; }
            public string CodeType { get; }

            /// <summary>The suffix of the codec's Write_ and Read_ methods.</summary>
            public string Name { get; }

            /// <summary>
            /// The struct as its field accessors name it: <see cref="CodeType"/>, or for a
            /// generic struct its definition over the accessor class's type parameters.
            /// </summary>
            public string AccessorOwner { get; }

            /// <summary>The struct's type arguments, outermost containing type first; empty unless generic.</summary>
            public List<string> TypeArguments { get; }
            public List<NetStructField> Fields { get; } = new List<NetStructField>();
        }

        /// <summary>
        /// The codec of one enum. The wire carries the value as a varint u32,
        /// and a reader accepts only the values the enum defines, or for a
        /// [Flags] enum any combination of its defined bits.
        /// </summary>
        private sealed class NetEnumCodec
        {
            public NetEnumCodec(
                string canonicalName,
                string codeType,
                bool isFlags,
                List<KeyValuePair<uint, string>> members
            )
            {
                CanonicalName = canonicalName;
                CodeType = codeType;
                Name = GeneratorNaming.Mangle(canonicalName);
                IsFlags = isFlags;
                Members = members;
            }

            public string CanonicalName { get; }
            public string CodeType { get; }

            /// <summary>The suffix of the codec's Write_ and Read_ methods.</summary>
            public string Name { get; }
            public bool IsFlags { get; }

            /// <summary>Each defined value the wire can carry, with the first member that has it, by value.</summary>
            public List<KeyValuePair<uint, string>> Members { get; }
        }

        private sealed class NetStructField
        {
            public NetStructField(string name, NetWireType type, bool accessible, string accessorType)
            {
                Name = name;
                Type = type;
                Accessible = accessible;
                AccessorType = accessorType;
            }

            public string Name { get; }
            public NetWireType Type { get; }

            /// <summary>
            /// False for a non-public [SerializeField] field, which the codec reaches through an accessor.
            /// </summary>
            public bool Accessible { get; }

            /// <summary>
            /// The field's type as its accessor returns it, over the same type parameters as
            /// <see cref="NetStructCodec.AccessorOwner"/>.
            /// </summary>
            public string AccessorType { get; }
        }

        /// <summary>Classifies field and parameter types for the wire within one compilation.</summary>
        private sealed class NetTypeClassifier
        {
            private readonly Compilation _compilation;
            private readonly Dictionary<string, NetStructCodec> _structs = new Dictionary<string, NetStructCodec>(
                StringComparer.Ordinal
            );
            private readonly Dictionary<string, NetEnumCodec> _enums = new Dictionary<string, NetEnumCodec>(
                StringComparer.Ordinal
            );

            /// <summary>
            /// The structs whose fields are being classified, each with how many lists
            /// and arrays enclosed it, so a field that holds one again through at least
            /// one more is a back-reference to its codec.
            /// </summary>
            private readonly Dictionary<string, (NetStructCodec Codec, int Indirection)> _open = new Dictionary<
                string,
                (NetStructCodec Codec, int Indirection)
            >(StringComparer.Ordinal);

            /// <summary>The structs classified so far, in the order their codecs completed.</summary>
            private readonly List<string> _completed = new List<string>();

            /// <summary>How many lists and arrays enclose the type being classified.</summary>
            private int _indirection;

            public NetTypeClassifier(Compilation compilation)
            {
                _compilation = compilation;
            }

            /// <summary>The wire type of a field or property, or null with the reason it cannot be sent.</summary>
            public NetWireType? ClassifyMember(ISymbol member, ITypeSymbol type, out string reason)
            {
                if (HasReferenceAttribute(member))
                {
                    reason = ReferenceReason;
                    return null;
                }
                return Classify(type, false, out reason);
            }

            /// <summary>The wire type of an RPC parameter, or null with the reason it cannot be sent.</summary>
            public NetWireType? ClassifyParameter(ITypeSymbol type, out string reason) =>
                Classify(type, false, out reason);

            private NetWireType? Classify(ITypeSymbol type, bool inSequence, out string reason)
            {
                reason = string.Empty;
                string code = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                NetFieldKind? inline = ClassifySimple(type) ?? ClassifyMathStruct(type) ?? ClassifyEngineType(type);
                if (inline != null)
                    return new NetWireType(inline.Value, code);

                if (type.TypeKind == TypeKind.Enum)
                    return ClassifyEnum(type, code, out reason);

                if (type is IArrayTypeSymbol array)
                {
                    if (array.Rank != 1)
                    {
                        reason = "a multi-dimensional array cannot be sent";
                        return null;
                    }
                    return Sequence(NetFieldKind.Array, code, array.ElementType, inSequence, out reason);
                }
                if (GeneratorTypes.IsListType(type, out ITypeSymbol? listElement))
                    return Sequence(NetFieldKind.List, code, listElement!, inSequence, out reason);

                if (
                    type is INamedTypeSymbol nullable
                    && nullable.ConstructedFrom.SpecialType == SpecialType.System_Nullable_T
                )
                {
                    NetWireType? inner = Classify(nullable.TypeArguments[0], false, out reason);
                    return inner == null ? null : new NetWireType(NetFieldKind.OptionValue, code, inner);
                }

                if (GeneratorTypes.IsHashSetType(type, out _))
                {
                    reason = "HashSet<T> cannot be sent";
                    return null;
                }
                if (GeneratorTypes.IsDictionaryType(type, out _, out _))
                {
                    reason = "Dictionary<TKey, TValue> cannot be sent";
                    return null;
                }
                if (type is INamedTypeSymbol named && named.TypeKind == TypeKind.Struct)
                {
                    // A hand-written codec takes priority over the one the
                    // generator would build from a [Serializable] struct's fields.
                    if (named.AllInterfaces.Any(IsNetSerializable))
                        return ClassifyNetSerializable(named, code, out reason);
                    return ClassifyStruct(named, code, out reason);
                }

                string name = type.CanonicalName();
                reason =
                    type.TypeKind == TypeKind.Class
                        ? $"'{name}' is a class; the wire sends [Serializable] structs by value"
                        : $"'{name}' has no wire codec";
                return null;
            }

            /// <summary>An engine or framework type the runtime writes and reads with its own wire form.</summary>
            private static NetFieldKind? ClassifyEngineType(ITypeSymbol type)
            {
                if (!(type is INamedTypeSymbol named))
                    return null;
                if (GeneratorTypes.IsExactEngineType(named, "EntityRef"))
                    return NetFieldKind.EntityRef;
                if (named.Arity == 1 && GeneratorTypes.IsExactEngineType(named.OriginalDefinition, "AssetRef"))
                    return NetFieldKind.AssetRef;
                if (GeneratorTypes.IsExactSystemType(named, "Guid"))
                    return NetFieldKind.Guid;
                foreach (NetFieldKind kind in MathematicsKinds)
                {
                    if (GeneratorTypes.IsEngineType(named, "Acacia.Engine.Mathematics", kind.ToString()))
                        return kind;
                }
                return null;
            }

            /// <summary>The Acacia.Engine.Mathematics types the wire sends, each named as its kind.</summary>
            private static readonly NetFieldKind[] MathematicsKinds =
            {
                NetFieldKind.Color,
                NetFieldKind.Color32,
                NetFieldKind.Vector2Int,
                NetFieldKind.Vector3Int,
                NetFieldKind.Rect,
                NetFieldKind.RectInt,
            };

            private NetWireType? ClassifyEnum(ITypeSymbol type, string code, out string reason)
            {
                reason = string.Empty;
                string name = type.CanonicalName();
                if (_enums.TryGetValue(name, out NetEnumCodec? known))
                    return new NetWireType(NetFieldKind.Enum, code, enumCodec: known);
                if (!(type is INamedTypeSymbol named) || !IsWireUnderlyingType(named.EnumUnderlyingType))
                {
                    reason = $"'{name}' has an unsupported underlying type";
                    return null;
                }

                var members = new SortedDictionary<uint, string>();
                foreach (ISymbol member in named.GetMembers())
                {
                    if (
                        member is IFieldSymbol { HasConstantValue: true } field
                        && TryWireValue(field.ConstantValue, out uint value)
                        && !members.ContainsKey(value)
                    )
                    {
                        members.Add(value, field.Name);
                    }
                }
                bool isFlags = GeneratorTypes.HasAttribute(named, attribute =>
                    GeneratorTypes.IsExactSystemType(attribute, "FlagsAttribute")
                );
                var codec = new NetEnumCodec(name, code, isFlags, members.ToList());
                _enums[name] = codec;
                return new NetWireType(NetFieldKind.Enum, code, enumCodec: codec);
            }

            private static bool IsWireUnderlyingType(INamedTypeSymbol? underlying)
            {
                switch (underlying?.SpecialType)
                {
                    case SpecialType.System_Byte:
                    case SpecialType.System_SByte:
                    case SpecialType.System_UInt16:
                    case SpecialType.System_Int16:
                    case SpecialType.System_UInt32:
                    case SpecialType.System_Int32:
                    case SpecialType.System_UInt64:
                    case SpecialType.System_Int64:
                        return true;
                    default:
                        return false;
                }
            }

            /// <summary>The member's value as the wire's u32 discriminant, when it fits one.</summary>
            private static bool TryWireValue(object? constant, out uint value)
            {
                value = 0;
                switch (constant)
                {
                    case byte or ushort or uint or ulong:
                        ulong unsigned = Convert.ToUInt64(constant, System.Globalization.CultureInfo.InvariantCulture);
                        if (unsigned > uint.MaxValue)
                            return false;
                        value = (uint)unsigned;
                        return true;
                    case sbyte or short or int or long:
                        long signed = Convert.ToInt64(constant, System.Globalization.CultureInfo.InvariantCulture);
                        if (signed < 0 || signed > uint.MaxValue)
                            return false;
                        value = (uint)signed;
                        return true;
                    default:
                        return false;
                }
            }

            private NetWireType? Sequence(
                NetFieldKind kind,
                string code,
                ITypeSymbol elementType,
                bool inSequence,
                out string reason
            )
            {
                if (inSequence)
                {
                    reason = ListInListReason;
                    return null;
                }
                _indirection++;
                NetWireType? element = Classify(elementType, true, out reason);
                _indirection--;
                return element == null ? null : new NetWireType(kind, code, element);
            }

            private NetWireType? ClassifyNetSerializable(INamedTypeSymbol type, string code, out string reason)
            {
                reason = string.Empty;
                string name = type.CanonicalName();
                if (!_compilation.IsSymbolAccessibleWithin(type, _compilation.Assembly))
                {
                    reason = $"'{name}' is not accessible to generated code";
                    return null;
                }
                return new NetWireType(NetFieldKind.NetSerializable, code, canonicalName: name);
            }

            private static bool IsNetSerializable(INamedTypeSymbol type) =>
                GeneratorTypes.IsEngineType(type, "Acacia.Engine.Networking", "INetSerializable");

            private NetWireType? ClassifyStruct(INamedTypeSymbol type, string code, out string reason)
            {
                reason = string.Empty;
                string name = type.CanonicalName();
                if (_structs.TryGetValue(name, out NetStructCodec? known))
                    return new NetWireType(NetFieldKind.Struct, code, structCodec: known);
                if (_open.TryGetValue(name, out (NetStructCodec Codec, int Indirection) open))
                {
                    if (_indirection == open.Indirection)
                    {
                        reason =
                            $"'{name}' holds itself outside any list or array; a struct cycle must pass through a list "
                            + "or array, as a nullable holds its value inline";
                        return null;
                    }
                    return new NetWireType(NetFieldKind.Struct, code, structCodec: open.Codec);
                }
                // IsSerializable reads the metadata flag [Serializable] compiles to,
                // which a struct from another assembly carries in place of the attribute.
                if (!type.IsSerializable)
                {
                    reason = $"'{name}' is not marked [Serializable]";
                    return null;
                }
                // A closed generic struct gets its own codec. Bounding how deep type
                // arguments nest stops a struct whose fields construct it with ever
                // larger arguments (S<T> holding S<S<T>>[]) from expanding forever.
                if (GenericDepth(type) > MaxGenericDepth)
                {
                    reason = $"'{name}' nests generic type arguments more than {MaxGenericDepth} deep";
                    return null;
                }
                if (!_compilation.IsSymbolAccessibleWithin(type, _compilation.Assembly))
                {
                    reason = $"'{name}' is not accessible to generated code";
                    return null;
                }

                // UnsafeAccessor reaches a field of a generic struct only from a class
                // generic over the same type parameters, so accessors name the
                // struct's definition with those parameters renamed to the class's.
                List<ITypeParameterSymbol> parameters = Nesting(type.OriginalDefinition)
                    .SelectMany(owner => owner.TypeParameters)
                    .ToList();
                List<string> arguments = Nesting(type)
                    .SelectMany(owner => owner.TypeArguments)
                    .Select(argument => argument.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat))
                    .ToList();
                var codec = new NetStructCodec(
                    name,
                    code,
                    OverParameters(type.OriginalDefinition, parameters),
                    arguments
                );
                _open.Add(name, (codec, _indirection));
                int completed = _completed.Count;
                try
                {
                    foreach (IFieldSymbol field in GeneratorFields.Collect(type, _compilation.Assembly))
                    {
                        NetWireType? fieldType = ClassifyMember(field, field.Type, out string fieldReason);
                        if (fieldType == null)
                        {
                            reason =
                                $"field '{field.Name}' of '{name}' has type '{field.Type.CanonicalName()}': "
                                + $"{fieldReason}";
                            // A struct completed inside this one may hold it again, so
                            // none of them keeps a codec that names this failed one.
                            for (int index = completed; index < _completed.Count; index++)
                                _structs.Remove(_completed[index]);
                            _completed.RemoveRange(completed, _completed.Count - completed);
                            return null;
                        }
                        string accessorType = OverParameters(field.OriginalDefinition.Type, parameters);
                        codec.Fields.Add(new NetStructField(field.Name, fieldType, IsAccessible(field), accessorType));
                    }
                }
                finally
                {
                    _open.Remove(name);
                }
                _structs[name] = codec;
                _completed.Add(name);
                return new NetWireType(NetFieldKind.Struct, code, structCodec: codec);
            }

            /// <summary>
            /// How deep generic type arguments nest in <paramref name="type"/>: 0 for a non-generic type.
            /// </summary>
            private static int GenericDepth(ITypeSymbol type)
            {
                if (type is IArrayTypeSymbol array)
                    return GenericDepth(array.ElementType);
                if (!(type is INamedTypeSymbol named) || named.TypeArguments.Length == 0)
                    return 0;
                return 1 + named.TypeArguments.Max(GenericDepth);
            }

            /// <summary>The type and the types that contain it, outermost first.</summary>
            private static IEnumerable<INamedTypeSymbol> Nesting(INamedTypeSymbol type)
            {
                var chain = new List<INamedTypeSymbol>();
                for (INamedTypeSymbol? current = type; current != null; current = current.ContainingType)
                    chain.Insert(0, current);
                return chain;
            }

            /// <summary>
            /// The type's code with each of <paramref name="parameters"/> named as the accessor class's <c>__T</c>
            /// parameter at its index.
            /// </summary>
            private static string OverParameters(ITypeSymbol type, List<ITypeParameterSymbol> parameters) =>
                string.Concat(
                    type.ToDisplayParts(SymbolDisplayFormat.FullyQualifiedFormat)
                        .Select(part =>
                        {
                            int index = part.Symbol is ITypeParameterSymbol parameter
                                ? parameters.FindIndex(candidate =>
                                    SymbolEqualityComparer.Default.Equals(candidate, parameter)
                                )
                                : -1;
                            return index < 0 ? part.ToString() : AccessorTypeParameter(index);
                        })
                );

            private static bool IsAccessible(IFieldSymbol field) =>
                field.DeclaredAccessibility == Accessibility.Public
                || field.DeclaredAccessibility == Accessibility.Internal
                || field.DeclaredAccessibility == Accessibility.ProtectedOrInternal;

            private static bool HasReferenceAttribute(ISymbol member) =>
                GeneratorTypes.HasAttribute(member, attribute =>
                    GeneratorTypes.IsExactEngineType(attribute, "ReferenceAttribute")
                );
        }
    }
}
