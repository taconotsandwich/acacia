using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        /// <summary>
        /// The leaf types: one tree value each, read by the <c>DataValueReader</c> rule and
        /// written by the matching <c>TreeWriter</c> encoding.
        /// </summary>
        internal static class TreeLeaves
        {
            private const string Small = TreeWriterType + ".Of((long){0})";
            private const string Plain = TreeWriterType + ".Of({0})";

            public static Shape? Of(ITypeSymbol type, string code)
            {
                switch (type.SpecialType)
                {
                    case SpecialType.System_Boolean:
                        return Reader(code, "ToBoolean", Plain);
                    case SpecialType.System_SByte:
                        return Reader(code, "ToSByte", Small);
                    case SpecialType.System_Byte:
                        return Reader(code, "ToByte", Small);
                    case SpecialType.System_Int16:
                        return Reader(code, "ToInt16", Small);
                    case SpecialType.System_UInt16:
                        return Reader(code, "ToUInt16", Small);
                    case SpecialType.System_Int32:
                        return Reader(code, "ToInt32", Small);
                    case SpecialType.System_UInt32:
                        return Reader(code, "ToUInt32", Small);
                    case SpecialType.System_Int64:
                        return Reader(code, "ToInt64", Plain);
                    case SpecialType.System_UInt64:
                        return Reader(code, "ToUInt64", Plain);
                    case SpecialType.System_Char:
                        return Reader(code, "ToChar", Plain);
                    case SpecialType.System_Single:
                        return Reader(code, "ToSingle", Plain);
                    case SpecialType.System_Double:
                        return Reader(code, "ToDouble", Plain);
                    case SpecialType.System_String:
                        return Shape.Leaf(code, TreeReaderType + ".StringOf({0})", Plain);
                }
                if (type is INamedTypeSymbol audio && AudioLeaf(audio, code) is { } audioLeaf)
                    return audioLeaf;
                if (type.TypeKind == TypeKind.Enum)
                {
                    string[] former = FormerMembers(type);
                    return former.Length == 0
                        ? Shape.Leaf(
                            code,
                            DataValueReaderType + ".ToEnum<" + code + ">({0})",
                            TreeWriterType + ".OfEnum({0})"
                        )
                        : Shape.EnumLeaf(code, former);
                }
                if (type is not INamedTypeSymbol named)
                    return null;
                if (GeneratorTypes.IsExactSystemType(named, "Guid"))
                    return Reader(code, "ToGuid", Plain);
                if (IsNumericsType(named))
                    return Reader(code, "To" + named.Name, Plain);
                if (IsMathematicsType(named))
                    return Reader(code, "To" + named.Name, Plain);
                if (GeneratorTypes.IsExactEngineType(named, "EntityRef"))
                    return Reader(code, "ToEntityRef", Plain);
                if (
                    GeneratorTypes.IsExactEngineType(named.OriginalDefinition, "AssetRef")
                    && named.TypeArguments.Length == 1
                )
                {
                    string asset = named.TypeArguments[0].ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                    return Shape.Leaf(code, DataValueReaderType + ".ToAssetRef<" + asset + ">({0})", Plain);
                }
                return null;
            }

            /// <summary>
            /// How a dictionary key or a set element of <paramref name="type"/> is spelled, or null when it cannot be
            /// one.
            /// </summary>
            public static KeyKind? KeyKindOf(ITypeSymbol type) =>
                type.SpecialType switch
                {
                    SpecialType.System_String => KeyKind.String,
                    SpecialType.System_SByte
                    or SpecialType.System_Byte
                    or SpecialType.System_Int16
                    or SpecialType.System_UInt16
                    or SpecialType.System_Int32
                    or SpecialType.System_UInt32
                    or SpecialType.System_Int64 => KeyKind.Integer,
                    SpecialType.System_UInt64 => KeyKind.UInt64,
                    _ => type.TypeKind == TypeKind.Enum ? KeyKind.Enum : (KeyKind?)null,
                };

            /// <summary>
            /// The old names <c>[FormerlyNamed]</c> gives the members of the enum
            /// <paramref name="type"/>, each followed by the member's current name. An old name
            /// that a member still has, or that an earlier member claims, is left out.
            /// </summary>
            public static string[] FormerMembers(ITypeSymbol type)
            {
                if (type.TypeKind != TypeKind.Enum)
                    return new string[0];
                List<IFieldSymbol> members = type.GetMembers()
                    .OfType<IFieldSymbol>()
                    .Where(member => member.IsConst)
                    .ToList();
                var taken = new HashSet<string>(members.Select(member => member.Name), StringComparer.Ordinal);
                var pairs = new List<string>();
                foreach (IFieldSymbol member in members)
                {
                    foreach (string name in GeneratorTypes.FormerNames(member))
                    {
                        if (!taken.Add(name))
                            continue;
                        pairs.Add(name);
                        pairs.Add(member.Name);
                    }
                }
                return pairs.ToArray();
            }

            private static Shape Reader(string code, string method, string write) =>
                Shape.Leaf(code, DataValueReaderType + "." + method + "({0})", write);

            /// <summary>
            /// The audio settings values that keep the native mixer's spelling, read and written by
            /// <c>AudioSettingsDataValues</c>: a backend by its native id, and a speaker layout and
            /// an effect preset as the tables the native configuration holds.
            /// </summary>
            private static Shape? AudioLeaf(INamedTypeSymbol type, string code)
            {
                string? value = type.Name switch
                {
                    "AudioBackend" => "Backend",
                    "AudioSpeakerLayout" => "SpeakerLayout",
                    "AudioEffectPreset" => "Effect",
                    _ => null,
                };
                if (value == null || !GeneratorTypes.IsEngineType(type, "Acacia.Engine.Audio", type.Name))
                    return null;
                const string values = "global::Acacia.Engine.CompilerServices.AudioSettingsDataValues.";
                return Shape.Leaf(code, values + "Read" + value + "({0})", values + "Write" + value + "({0})");
            }

            /// <summary>
            /// <c>System.Numerics</c> vectors, quaternion and matrix, from whichever framework assembly declares them.
            /// </summary>
            private static bool IsNumericsType(INamedTypeSymbol type)
            {
                if (
                    type.Name is not ("Vector2" or "Vector3" or "Vector4" or "Quaternion" or "Matrix4x4")
                    || type.ContainingType != null
                    || type.ContainingNamespace?.ToDisplayString() != "System.Numerics"
                )
                {
                    return false;
                }
                string? assembly = type.ContainingAssembly?.Name;
                return assembly
                    is "System.Private.CoreLib"
                        or "System.Runtime"
                        or "System.Numerics.Vectors"
                        or "System.Numerics"
                        or "netstandard"
                        or "mscorlib";
            }

            private static bool IsMathematicsType(INamedTypeSymbol type) =>
                type.Name is "Color" or "Color32" or "Rect" or "RectInt" or "RangeInt" or "Vector2Int" or "Vector3Int"
                && GeneratorTypes.IsEngineType(type, "Acacia.Engine.Mathematics", type.Name);
        }
    }
}
