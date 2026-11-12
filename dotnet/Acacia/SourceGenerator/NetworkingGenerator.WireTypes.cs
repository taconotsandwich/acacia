// How field and parameter types go on the wire. A type is classified once
// into a NetWireType: a primitive, math struct or engine type written inline, an array,
// List<T> or Nullable<T> of an element, or an enum or [Serializable] struct
// that has its own codec in the generated NetworkCodecs class. A struct's fields come
// in declaration order through GeneratorFields, so a struct from another
// assembly contributes its public fields only. A type the wire cannot send
// classifies to null with the reason the diagnostic names.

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

        /// <summary>How one value goes on the wire.</summary>
        private sealed class NetWireType
        {
            public NetWireType(
                NetFieldKind kind,
                string codeType,
                NetWireType? element = null,
                NetStructCodec? structCodec = null,
                NetEnumCodec? enumCodec = null,
                ulong layoutHash = 0)
            {
                Kind = kind;
                CodeType = codeType;
                Element = element;
                Struct = structCodec;
                Enum = enumCodec;
                LayoutHash = layoutHash;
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
        }

        /// <summary>The codec of one [Serializable] struct: its serialized fields in order.</summary>
        private sealed class NetStructCodec
        {
            public NetStructCodec(string canonicalName, string codeType)
            {
                CanonicalName = canonicalName;
                CodeType = codeType;
                Name = GeneratorNaming.Mangle(canonicalName);
            }

            public string CanonicalName { get; }
            public string CodeType { get; }
            /// <summary>The suffix of the codec's Write_ and Read_ methods.</summary>
            public string Name { get; }
            public List<NetStructField> Fields { get; } = new List<NetStructField>();
        }

        /// <summary>
        /// The codec of one enum. The wire carries the value as a varint u32,
        /// and a reader accepts only the values the enum defines, or for a
        /// [Flags] enum any combination of its defined bits.
        /// </summary>
        private sealed class NetEnumCodec
        {
            public NetEnumCodec(string canonicalName, string codeType, bool isFlags, List<KeyValuePair<uint, string>> members)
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
            public NetStructField(string name, NetWireType type, bool accessible)
            {
                Name = name;
                Type = type;
                Accessible = accessible;
            }

            public string Name { get; }
            public NetWireType Type { get; }
            /// <summary>False for a non-public [SerializeField] field, which the codec reaches through an accessor.</summary>
            public bool Accessible { get; }
        }

        /// <summary>Classifies field and parameter types for the wire within one compilation.</summary>
        private sealed class NetTypeClassifier
        {
            private readonly Compilation _compilation;
            private readonly Dictionary<string, NetStructCodec> _structs = new Dictionary<string, NetStructCodec>(StringComparer.Ordinal);
            private readonly Dictionary<string, NetEnumCodec> _enums = new Dictionary<string, NetEnumCodec>(StringComparer.Ordinal);
            private readonly HashSet<string> _open = new HashSet<string>(StringComparer.Ordinal);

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
            public NetWireType? ClassifyParameter(ITypeSymbol type, out string reason) => Classify(type, false, out reason);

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

                if (type is INamedTypeSymbol nullable
                    && nullable.ConstructedFrom.SpecialType == SpecialType.System_Nullable_T)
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
                    return ClassifyStruct(named, code, out reason);

                string name = type.CanonicalName();
                reason = type.TypeKind == TypeKind.Class
                    ? $"'{name}' is a class; the wire sends [Serializable] structs by value"
                    : $"'{name}' has no wire codec";
                return null;
            }

            /// <summary>An engine type the runtime writes and reads with its own wire form.</summary>
            private static NetFieldKind? ClassifyEngineType(ITypeSymbol type)
            {
                if (!(type is INamedTypeSymbol named))
                    return null;
                if (GeneratorTypes.IsExactEngineType(named, "EntityRef"))
                    return NetFieldKind.EntityRef;
                if (named.Arity == 1 && GeneratorTypes.IsExactEngineType(named.OriginalDefinition, "AssetRef"))
                    return NetFieldKind.AssetRef;
                if (GeneratorTypes.IsEngineType(named, "Acacia.Engine.Mathematics", "Color"))
                    return NetFieldKind.Color;
                return null;
            }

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
                    if (member is IFieldSymbol { HasConstantValue: true } field
                        && TryWireValue(field.ConstantValue, out uint value)
                        && !members.ContainsKey(value))
                    {
                        members.Add(value, field.Name);
                    }
                }
                bool isFlags = GeneratorTypes.HasAttribute(named, attribute => GeneratorTypes.IsExactSystemType(attribute, "FlagsAttribute"));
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
                        if (unsigned > uint.MaxValue) return false;
                        value = (uint)unsigned;
                        return true;
                    case sbyte or short or int or long:
                        long signed = Convert.ToInt64(constant, System.Globalization.CultureInfo.InvariantCulture);
                        if (signed < 0 || signed > uint.MaxValue) return false;
                        value = (uint)signed;
                        return true;
                    default:
                        return false;
                }
            }

            private NetWireType? Sequence(NetFieldKind kind, string code, ITypeSymbol elementType, bool inSequence, out string reason)
            {
                if (inSequence)
                {
                    reason = ListInListReason;
                    return null;
                }
                NetWireType? element = Classify(elementType, true, out reason);
                return element == null ? null : new NetWireType(kind, code, element);
            }

            private NetWireType? ClassifyStruct(INamedTypeSymbol type, string code, out string reason)
            {
                reason = string.Empty;
                string name = type.CanonicalName();
                if (_structs.TryGetValue(name, out NetStructCodec? known))
                    return new NetWireType(NetFieldKind.Struct, code, structCodec: known);
                if (_open.Contains(name))
                {
                    reason = $"'{name}' contains itself, which the wire cannot bound";
                    return null;
                }
                // IsSerializable reads the metadata flag [Serializable] compiles to,
                // which a struct from another assembly carries in place of the attribute.
                if (!type.IsSerializable)
                {
                    reason = $"'{name}' is not marked [Serializable]";
                    return null;
                }
                if (type.IsGenericType)
                {
                    reason = $"'{name}' is a generic struct";
                    return null;
                }
                if (!_compilation.IsSymbolAccessibleWithin(type, _compilation.Assembly))
                {
                    reason = $"'{name}' is not accessible to generated code";
                    return null;
                }

                var codec = new NetStructCodec(name, code);
                _open.Add(name);
                try
                {
                    foreach (IFieldSymbol field in GeneratorFields.Collect(type, _compilation.Assembly))
                    {
                        NetWireType? fieldType = ClassifyMember(field, field.Type, out string fieldReason);
                        if (fieldType == null)
                        {
                            reason = $"field '{field.Name}' of '{name}' has type '{field.Type.CanonicalName()}': {fieldReason}";
                            return null;
                        }
                        codec.Fields.Add(new NetStructField(field.Name, fieldType, IsAccessible(field)));
                    }
                }
                finally
                {
                    _open.Remove(name);
                }
                _structs[name] = codec;
                return new NetWireType(NetFieldKind.Struct, code, structCodec: codec);
            }

            private static bool IsAccessible(IFieldSymbol field) =>
                field.DeclaredAccessibility == Accessibility.Public
                || field.DeclaredAccessibility == Accessibility.Internal
                || field.DeclaredAccessibility == Accessibility.ProtectedOrInternal;

            private static bool HasReferenceAttribute(ISymbol member) =>
                GeneratorTypes.HasAttribute(member, attribute => GeneratorTypes.IsExactEngineType(attribute, "ReferenceAttribute"));
        }
    }
}
