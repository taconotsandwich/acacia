// Encode and decode statements for one wire type, and the NetworkCodecs class
// that holds one Write_/Read_ pair per enum and [Serializable] struct a
// message or RPC sends. A struct is the plain concatenation of its fields in declaration
// order, as postcard writes a Rust struct. A sequence never directly holds a
// sequence and an option holds a value type, so the loop locals of nested
// statements never meet: a struct inside a sequence goes through its own
// codec method.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator
    {
        private const string CodecClass = "global::Acacia.Engine.Generated.NetworkCodecs";

        /// <summary>
        /// Writes <paramref name="lhs"/>, the field or parameter <paramref name="name"/>, to <paramref name="writer"/>.
        /// </summary>
        private static string EmitEncodeStatement(string writer, string lhs, NetWireType type, string name)
        {
            switch (type.Kind)
            {
                case NetFieldKind.U8:
                    return $"{writer}.WriteU8({lhs});";
                case NetFieldKind.I8:
                    return $"{writer}.WriteI8({lhs});";
                case NetFieldKind.U16:
                    return $"{writer}.WriteU16({lhs});";
                case NetFieldKind.I16:
                    return $"{writer}.WriteI16({lhs});";
                case NetFieldKind.U32:
                    return $"{writer}.WriteU32({lhs});";
                case NetFieldKind.I32:
                    return $"{writer}.WriteI32({lhs});";
                case NetFieldKind.U64:
                    return $"{writer}.WriteU64({lhs});";
                case NetFieldKind.I64:
                    return $"{writer}.WriteI64({lhs});";
                case NetFieldKind.F32:
                    return $"{writer}.WriteF32({lhs});";
                case NetFieldKind.F64:
                    return $"{writer}.WriteF64({lhs});";
                case NetFieldKind.Bool:
                    return $"{writer}.WriteBool({lhs});";
                case NetFieldKind.String:
                    return $"{writer}.WriteString({lhs});";
                case NetFieldKind.Enum:
                    return $"{CodecClass}.Write_{type.Enum!.Name}(ref {writer}, {lhs});";
                case NetFieldKind.Array:
                case NetFieldKind.List:
                {
                    string countExpr = type.Kind == NetFieldKind.Array ? $"{lhs}.Length" : $"{lhs}.Count";
                    StringBuilder b = new StringBuilder();
                    b.Append("{ if (")
                        .Append(lhs)
                        .Append(" is null) throw new global::System.InvalidOperationException(\"NetMessage field '")
                        .Append(GeneratorStrings.LiteralBody(name))
                        .Append("' is null.\"); ")
                        .Append("var __c = ")
                        .Append(countExpr)
                        .Append("; ")
                        .Append(writer)
                        .Append(".WriteSeqLen(__c); ")
                        .Append("if (__c > 0) for (int __i = 0; __i < __c; __i++) ")
                        .Append(EmitEncodeStatement(writer, $"{lhs}[__i]", type.Element!, name))
                        .Append(" }");
                    return b.ToString();
                }
                case NetFieldKind.OptionValue:
                {
                    StringBuilder b = new StringBuilder();
                    b.Append("{ if (")
                        .Append(lhs)
                        .Append(".HasValue) { ")
                        .Append(writer)
                        .Append(".WriteOptionTag(true); ")
                        .Append(EmitEncodeStatement(writer, $"{lhs}.Value", type.Element!, name))
                        .Append(" } else { ")
                        .Append(writer)
                        .Append(".WriteOptionTag(false); } }");
                    return b.ToString();
                }
                case NetFieldKind.Vector2:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); }}";
                case NetFieldKind.Vector3:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); {writer}."
                        + $"WriteF32(__v.Z); }}";
                case NetFieldKind.Vector4:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); {writer}."
                        + $"WriteF32(__v.Z); {writer}.WriteF32(__v.W); }}";
                case NetFieldKind.Quaternion:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); {writer}."
                        + $"WriteF32(__v.Z); {writer}.WriteF32(__v.W); }}";
                case NetFieldKind.AssetRef:
                    return $"{writer}.WriteAssetId({lhs}.Id);";
                case NetFieldKind.Entity:
                case NetFieldKind.Color:
                case NetFieldKind.Guid:
                case NetFieldKind.Color32:
                case NetFieldKind.Vector2Int:
                case NetFieldKind.Vector3Int:
                case NetFieldKind.Rect:
                case NetFieldKind.RectInt:
                case NetFieldKind.Matrix4x4:
                    return $"{writer}.Write{type.Kind}({lhs});";
                case NetFieldKind.Struct:
                    return $"{CodecClass}.Write_{type.Struct!.Name}(ref {writer}, {lhs});";
                case NetFieldKind.NetSerializable:
                    return $"global::Acacia.Engine.CompilerServices.NetCodec.Write(ref {writer}, {lhs});";
                case NetFieldKind.InputFrame:
                    return $"{lhs}.WriteRpc(ref {writer});";
                default:
                    throw new InvalidOperationException("No encoder for wire kind " + type.Kind + ".");
            }
        }

        /// <summary>
        /// Reads a value of <paramref name="type"/> from <paramref name="reader"/> into <paramref name="lhs"/>.
        /// </summary>
        private static string EmitDecodeStatement(string reader, string lhs, NetWireType type)
        {
            switch (type.Kind)
            {
                case NetFieldKind.U8:
                    return $"{lhs} = {reader}.ReadU8();";
                case NetFieldKind.I8:
                    return $"{lhs} = {reader}.ReadI8();";
                case NetFieldKind.U16:
                    return $"{lhs} = {reader}.ReadU16();";
                case NetFieldKind.I16:
                    return $"{lhs} = {reader}.ReadI16();";
                case NetFieldKind.U32:
                    return $"{lhs} = {reader}.ReadU32();";
                case NetFieldKind.I32:
                    return $"{lhs} = {reader}.ReadI32();";
                case NetFieldKind.U64:
                    return $"{lhs} = {reader}.ReadU64();";
                case NetFieldKind.I64:
                    return $"{lhs} = {reader}.ReadI64();";
                case NetFieldKind.F32:
                    return $"{lhs} = {reader}.ReadF32();";
                case NetFieldKind.F64:
                    return $"{lhs} = {reader}.ReadF64();";
                case NetFieldKind.Bool:
                    return $"{lhs} = {reader}.ReadBool();";
                case NetFieldKind.String:
                    return $"{lhs} = {reader}.ReadString();";
                case NetFieldKind.Enum:
                    return $"{lhs} = {CodecClass}.Read_{type.Enum!.Name}(ref {reader});";
                case NetFieldKind.Array:
                {
                    int min = MinWireBytes(type.Element!);
                    StringBuilder b = new StringBuilder();
                    b.Append("{ int __c = ")
                        .Append(reader)
                        .Append(".ReadSeqLen(")
                        .Append(min)
                        .Append("); ")
                        .Append(lhs)
                        .Append(" = new ")
                        .Append(type.Element!.CodeType)
                        .Append("[__c]; ")
                        .Append("for (int __i = 0; __i < __c; __i++) ")
                        .Append(EmitElementDecode(reader, $"{lhs}[__i]", type.Element, min))
                        .Append(" }");
                    return b.ToString();
                }
                case NetFieldKind.List:
                {
                    int min = MinWireBytes(type.Element!);
                    StringBuilder b = new StringBuilder();
                    b.Append("{ int __c = ")
                        .Append(reader)
                        .Append(".ReadSeqLen(")
                        .Append(min)
                        .Append("); ")
                        .Append(lhs)
                        .Append(" = new ")
                        .Append(type.CodeType)
                        .Append("(__c); ")
                        .Append("for (int __i = 0; __i < __c; __i++) { ")
                        .Append(type.Element!.CodeType)
                        .Append(" __e = default; ")
                        .Append(EmitElementDecode(reader, "__e", type.Element, min))
                        .Append(" ")
                        .Append(lhs)
                        .Append(".Add(__e); } }");
                    return b.ToString();
                }
                case NetFieldKind.OptionValue:
                {
                    StringBuilder b = new StringBuilder();
                    b.Append("{ if (")
                        .Append(reader)
                        .Append(".ReadOptionTag()) { ")
                        .Append(type.Element!.CodeType)
                        .Append(" __v = default; ")
                        .Append(EmitDecodeStatement(reader, "__v", type.Element))
                        .Append(" ")
                        .Append(lhs)
                        .Append(" = __v; } else { ")
                        .Append(lhs)
                        .Append(" = null; } }");
                    return b.ToString();
                }
                case NetFieldKind.Vector2:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); {lhs} = new global::"
                        + $"System.Numerics.Vector2(__x, __y); }}";
                case NetFieldKind.Vector3:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); float __z = {reader}."
                        + $"ReadF32(); {lhs} = new global::System.Numerics.Vector3(__x, __y, __z); }}";
                case NetFieldKind.Vector4:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); float __z = {reader}."
                        + $"ReadF32(); float __w = {reader}.ReadF32(); {lhs} = new global::System.Numerics.Vector4(__x,"
                        + $" __y, __z, __w); }}";
                case NetFieldKind.Quaternion:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); float __z = {reader}."
                        + $"ReadF32(); float __w = {reader}.ReadF32(); {lhs} = new global::System.Numerics."
                        + $"Quaternion(__x, __y, __z, __w); }}";
                case NetFieldKind.AssetRef:
                    return $"{lhs} = new {type.CodeType}({reader}.ReadAssetId());";
                case NetFieldKind.Entity:
                case NetFieldKind.Color:
                case NetFieldKind.Guid:
                case NetFieldKind.Color32:
                case NetFieldKind.Vector2Int:
                case NetFieldKind.Vector3Int:
                case NetFieldKind.Rect:
                case NetFieldKind.RectInt:
                case NetFieldKind.Matrix4x4:
                    return $"{lhs} = {reader}.Read{type.Kind}();";
                case NetFieldKind.Struct:
                    return $"{lhs} = {CodecClass}.Read_{type.Struct!.Name}(ref {reader});";
                case NetFieldKind.NetSerializable:
                    return $"{lhs} = global::Acacia.Engine.CompilerServices.NetCodec"
                        + $".Read<{type.CodeType}>(ref {reader});";
                case NetFieldKind.InputFrame:
                    return $"{lhs} = {type.CodeType}.ReadRpc(ref {reader});";
                default:
                    throw new InvalidOperationException("No decoder for wire kind " + type.Kind + ".");
            }
        }

        /// <summary>
        /// Reads one sequence element. An element that may take no bytes
        /// (<paramref name="min"/> is 0) is a struct or a hand-written codec
        /// read in one call, and the reader charges it to its empty-element
        /// budget when it took none, so a huge count of them stays bounded.
        /// </summary>
        private static string EmitElementDecode(string reader, string lhs, NetWireType element, int min)
        {
            string decode = EmitDecodeStatement(reader, lhs, element);
            return min > 0 ? decode : $"{{ int __s = {reader}.Position; {decode} {reader}.EndElement(__s); }}";
        }

        /// <summary>
        /// The fewest bytes a value of <paramref name="type"/> takes on the
        /// wire; 0 when it may take none, as a field-less struct or a
        /// hand-written codec may. A sequence's length check divides the bytes
        /// left by its element's minimum.
        /// </summary>
        private static int MinWireBytes(NetWireType type)
        {
            switch (type.Kind)
            {
                case NetFieldKind.F32:
                case NetFieldKind.Color32:
                    return 4;
                case NetFieldKind.F64:
                case NetFieldKind.Vector2:
                    return 8;
                case NetFieldKind.Vector3:
                    return 12;
                case NetFieldKind.Vector4:
                case NetFieldKind.Quaternion:
                case NetFieldKind.Color:
                case NetFieldKind.Rect:
                    return 16;
                case NetFieldKind.AssetRef:
                case NetFieldKind.Guid:
                    return 17;
                case NetFieldKind.Vector2Int:
                    return 2;
                case NetFieldKind.Vector3Int:
                    return 3;
                case NetFieldKind.RectInt:
                    return 4;
                case NetFieldKind.Matrix4x4:
                    return 64;
                case NetFieldKind.NetSerializable:
                    return 0;
                case NetFieldKind.Struct:
                {
                    long sum = 0;
                    foreach (NetStructField field in type.Struct!.Fields)
                        sum += MinWireBytes(field.Type);
                    return (int)Math.Min(sum, int.MaxValue);
                }
                default:
                    // Integers, bool, string, enum, sequence and option
                    // lengths or tags, entity references and input frames
                    // start with at least one byte.
                    return 1;
            }
        }

        /// <summary>Every enum and struct codec the given wire types reach, each ordered by codec name.</summary>
        private static void CollectCodecs(
            IEnumerable<NetWireType> roots,
            out List<NetEnumCodec> enums,
            out List<NetStructCodec> structs
        )
        {
            var foundEnums = new Dictionary<string, NetEnumCodec>(StringComparer.Ordinal);
            var foundStructs = new Dictionary<string, NetStructCodec>(StringComparer.Ordinal);
            var pending = new Stack<NetWireType>(roots);
            while (pending.Count != 0)
            {
                NetWireType type = pending.Pop();
                if (type.Element != null)
                    pending.Push(type.Element);
                if (type.Enum != null && !foundEnums.ContainsKey(type.Enum.Name))
                    foundEnums.Add(type.Enum.Name, type.Enum);
                if (type.Struct != null && !foundStructs.ContainsKey(type.Struct.Name))
                {
                    foundStructs.Add(type.Struct.Name, type.Struct);
                    foreach (NetStructField field in type.Struct.Fields)
                        pending.Push(field.Type);
                }
            }
            enums = foundEnums.Values.OrderBy(codec => codec.Name, StringComparer.Ordinal).ToList();
            structs = foundStructs.Values.OrderBy(codec => codec.Name, StringComparer.Ordinal).ToList();
        }

        /// <summary>The NetworkCodecs class, or nothing when no message or RPC sends an enum or struct.</summary>
        private static void EmitCodecs(StringBuilder sb, IEnumerable<NetWireType> roots)
        {
            CollectCodecs(roots, out List<NetEnumCodec> enums, out List<NetStructCodec> structs);
            if (enums.Count == 0 && structs.Count == 0)
                return;
            sb.AppendLine(
                "    /// <summary>Postcard codecs of the enums and [Serializable] structs messages and RPCs send.</"
                    + "summary>"
            );
            sb.AppendLine("    internal static class NetworkCodecs");
            sb.AppendLine("    {");
            var body = new StringBuilder();
            foreach (NetEnumCodec codec in enums)
                EmitEnumCodec(body, codec);
            foreach (NetStructCodec codec in structs)
                EmitStructCodec(body, codec);
            // Each codec ends with a blank line; the class ends without one.
            sb.AppendLine(body.ToString().TrimEnd());
            sb.AppendLine("    }");
            sb.AppendLine();
        }

        private static void EmitEnumCodec(StringBuilder sb, NetEnumCodec codec)
        {
            string undefined =
                "throw new global::System.InvalidOperationException(\"Received undefined value \" + raw + \" for enum "
                + $"'{GeneratorStrings.LiteralBody(codec.CanonicalName)}'.\");";
            sb.AppendLine(
                $"        internal static void Write_{codec.Name}(ref PostcardWriter writer, {codec.CodeType} value) =>"
            );
            sb.AppendLine("            writer.WriteEnumDiscriminant(checked((uint)value));");
            sb.AppendLine();
            sb.AppendLine($"        internal static {codec.CodeType} Read_{codec.Name}(ref PostcardReader reader)");
            sb.AppendLine("        {");
            sb.AppendLine("            uint raw = reader.ReadEnumDiscriminant();");
            if (codec.IsFlags)
            {
                uint mask = 0;
                foreach (KeyValuePair<uint, string> member in codec.Members)
                    mask |= member.Key;
                sb.AppendLine($"            if ((raw & ~{mask}u) != 0) {undefined}");
                sb.AppendLine($"            return ({codec.CodeType})raw;");
            }
            else
            {
                sb.AppendLine("            switch (raw)");
                sb.AppendLine("            {");
                foreach (KeyValuePair<uint, string> member in codec.Members)
                    sb.AppendLine($"                case {member.Key}u: return {codec.CodeType}.@{member.Value};");
                sb.AppendLine($"                default: {undefined}");
                sb.AppendLine("            }");
            }
            sb.AppendLine("        }");
            sb.AppendLine();
        }

        /// <summary>
        /// Whether <paramref name="codec"/> holds itself, directly or through other
        /// structs, so its codec counts how deep it nests and stops at
        /// <c>PostcardReader.MaxRecursionDepth</c>. The answer depends only on the
        /// struct, never on which struct the generator met first, so each of two
        /// structs that hold each other counts, as a Rust peer counts them.
        /// </summary>
        private static bool HoldsItself(NetStructCodec codec)
        {
            var seen = new HashSet<string>(StringComparer.Ordinal);
            var pending = new Stack<NetStructCodec>();
            pending.Push(codec);
            while (pending.Count > 0)
            {
                foreach (NetStructField field in pending.Pop().Fields)
                {
                    NetWireType type = field.Type;
                    while (type.Element != null)
                        type = type.Element;
                    if (type.Struct == null)
                        continue;
                    if (type.Struct.Name == codec.Name)
                        return true;
                    if (seen.Add(type.Struct.Name))
                        pending.Push(type.Struct);
                }
            }
            return false;
        }

        private static void EmitStructCodec(StringBuilder sb, NetStructCodec codec)
        {
            // A struct that holds its own type counts its levels both ways.
            bool holdsItself = HoldsItself(codec);
            string recursive = $"Recursive(\"{GeneratorStrings.LiteralBody(codec.CanonicalName)}\");";
            sb.AppendLine(
                $"        internal static void Write_{codec.Name}(ref PostcardWriter writer, {codec.CodeType} value)"
            );
            sb.AppendLine("        {");
            if (holdsItself)
                sb.AppendLine("            writer.Enter" + recursive);
            foreach (NetStructField field in codec.Fields)
                sb.AppendLine(
                    "            " + EmitEncodeStatement("writer", FieldAccess(codec, field), field.Type, field.Name)
                );
            if (holdsItself)
                sb.AppendLine("            writer.ExitRecursive();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine($"        internal static {codec.CodeType} Read_{codec.Name}(ref PostcardReader reader)");
            sb.AppendLine("        {");
            sb.AppendLine($"            {codec.CodeType} value = default;");
            if (holdsItself)
                sb.AppendLine("            reader.Enter" + recursive);
            foreach (NetStructField field in codec.Fields)
                sb.AppendLine("            " + EmitDecodeStatement("reader", FieldAccess(codec, field), field.Type));
            if (holdsItself)
                sb.AppendLine("            reader.ExitRecursive();");
            sb.AppendLine("            return value;");
            sb.AppendLine("        }");
            sb.AppendLine();
            List<NetStructField> hidden = codec.Fields.Where(field => !field.Accessible).ToList();
            if (hidden.Count == 0)
                return;
            // A generic struct's accessors live in a class generic over its type
            // parameters, which UnsafeAccessor requires to find the field.
            bool generic = codec.TypeArguments.Count > 0;
            string indent = generic ? "            " : "        ";
            if (generic)
            {
                string parameters = string.Join(
                    ", ",
                    codec.TypeArguments.Select((_, index) => AccessorTypeParameter(index))
                );
                sb.AppendLine($"        private static class Fields_{codec.Name}<{parameters}>");
                sb.AppendLine("        {");
            }
            for (int index = 0; index < hidden.Count; index++)
            {
                NetStructField field = hidden[index];
                if (index > 0)
                    sb.AppendLine();
                sb.AppendLine(
                    $"{indent}[UnsafeAccessor(UnsafeAccessorKind.Field, Name = \""
                        + $"{GeneratorStrings.LiteralBody(field.Name)}\")]"
                );
                string visibility = generic ? "internal" : "private";
                sb.AppendLine(
                    $"{indent}{visibility} static extern ref {field.AccessorType} {AccessorName(codec, field)}(ref "
                        + $"{codec.AccessorOwner} value);"
                );
            }
            if (generic)
                sb.AppendLine("        }");
            sb.AppendLine();
        }

        /// <summary>
        /// The field of the codec's <c>value</c>, through its accessor when generated code cannot name it.
        /// </summary>
        private static string FieldAccess(NetStructCodec codec, NetStructField field)
        {
            if (field.Accessible)
                return "value.@" + field.Name;
            string accessor = AccessorName(codec, field) + "(ref value)";
            return codec.TypeArguments.Count == 0
                ? accessor
                : $"Fields_{codec.Name}<{string.Join(", ", codec.TypeArguments)}>.{accessor}";
        }

        private static string AccessorName(NetStructCodec codec, NetStructField field) =>
            codec.TypeArguments.Count == 0
                ? "Field_" + codec.Name + "_" + GeneratorNaming.Mangle(field.Name)
                : "Field_" + GeneratorNaming.Mangle(field.Name);

        /// <summary>The name of a generic accessor class's type parameter at <paramref name="index"/>.</summary>
        private static string AccessorTypeParameter(int index) => "__T" + index;
    }
}
