using System.Collections.Generic;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static List<SerializableFieldInfo> GetInlineSerializableFields(List<SerializableFieldInfo> fields)
        {
            List<SerializableFieldInfo> result = new List<SerializableFieldInfo>();
            foreach (SerializableFieldInfo f in fields)
            {
                result.Add(f);
            }
            return result;
        }

        /// <summary>
        /// Returns the write expression for a single element value given its category and a variable expression.
        /// The expression writes the raw value to "tw" (no field name or length prefix).
        /// </summary>
        private static string GetElementWriteExpression(
            string varExpr,
            string? category,
            string? typeName,
            string? enumUnderlyingType
        )
        {
            return category switch
            {
                "int"
                or "float"
                or "double"
                or "bool"
                or "long"
                or "byte"
                or "short"
                or "ushort"
                or "uint"
                or "ulong"
                or "sbyte" => $"tw.Write({varExpr})",
                "char" => $"tw.Write((ushort){varExpr})",
                "string" => $"{{ var __s = {varExpr}; if (__s == null) {{ tw.Write(-1); }} else {{ var __sb = Encoding."
                    + $"UTF8.GetBytes(__s); tw.Write(__sb.Length); tw.Write(__sb); }} }}",
                "Vector2" => $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); }}",
                "Vector3" => $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); }}",
                "Vector4" =>
                    $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}"
                        + $".W); }}",
                "Quaternion" =>
                    $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}"
                        + $".W); }}",
                "Matrix4x4" => $"{{ var __m = {varExpr}; tw.Write(__m.M11); tw.Write(__m.M12); tw.Write(__m.M13); tw."
                    + "Write(__m.M14); tw.Write(__m.M21); tw.Write(__m.M22); tw.Write(__m.M23); tw.Write(__m.M24); "
                    + "tw.Write(__m.M31); tw.Write(__m.M32); tw.Write(__m.M33); tw.Write(__m.M34); tw.Write(__m."
                    + $"M41); tw.Write(__m.M42); tw.Write(__m.M43); tw.Write(__m.M44); }}",
                "Color" => $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}"
                    + $".A); }}",
                "Color32" =>
                    $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}"
                        + $".A); }}",
                "Rect" => $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Width); tw."
                    + $"Write({varExpr}.Height); }}",
                "RangeInt" => $"{{ tw.Write({varExpr}.Start); tw.Write({varExpr}.Length); }}",
                "enum" => GetEnumElementWriteExpression(varExpr, typeName, enumUnderlyingType),
                "assetRef" => $"{{ var __assetId = {varExpr}.Id.ToString(); var __bytes = Encoding.UTF8."
                    + $"GetBytes(__assetId); tw.Write(__bytes.Length); tw.Write(__bytes); }}",
                _ => "{ }",
            };
        }

        private static string GetEnumElementWriteExpression(
            string varExpr,
            string? typeName,
            string? enumUnderlyingType
        ) =>
            enumUnderlyingType switch
            {
                "System.Byte" => $"tw.Write((byte){varExpr})",
                "System.SByte" => $"tw.Write((sbyte){varExpr})",
                "System.Int16" => $"tw.Write((short){varExpr})",
                "System.UInt16" => $"tw.Write((ushort){varExpr})",
                "System.Int32" => $"tw.Write((int){varExpr})",
                "System.UInt32" => $"tw.Write((uint){varExpr})",
                "System.Int64" => $"tw.Write((long){varExpr})",
                "System.UInt64" => $"tw.Write((ulong){varExpr})",
                _ => $"tw.Write((int){varExpr})",
            };

        /// <summary>
        /// Returns the read expression for a single element given its category.
        /// Reads from "r" (BinaryReader). For enum elements, typeName is needed for cast.
        /// </summary>
        private static string GetElementReadExpression(
            string? category,
            string? typeName,
            string? enumUnderlyingType
        ) =>
            category switch
            {
                "int" => "r.ReadInt32()",
                "float" => "r.ReadSingle()",
                "double" => "r.ReadDouble()",
                "bool" => "r.ReadBoolean()",
                "long" => "r.ReadInt64()",
                "byte" => "r.ReadByte()",
                "sbyte" => "r.ReadSByte()",
                "char" => "(char)r.ReadUInt16()",
                "short" => "r.ReadInt16()",
                "ushort" => "r.ReadUInt16()",
                "uint" => "r.ReadUInt32()",
                "ulong" => "r.ReadUInt64()",
                "string" => "((Func<string?>)(() => { int __slen = r.ReadInt32(); if (__slen < 0) return null; if "
                    + "(__slen == 0) return \"\"; return Encoding.UTF8.GetString(r.ReadBytes(__slen)); }))()",
                "Vector2" => "new Vector2(r.ReadSingle(), r.ReadSingle())",
                "Vector3" => "new Vector3(r.ReadSingle(), r.ReadSingle(), r.ReadSingle())",
                "Vector4" => "new Vector4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())",
                "Quaternion" => "new Quaternion(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())",
                "Matrix4x4" => "new Matrix4x4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r."
                    + "ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle()"
                    + ", r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r."
                    + "ReadSingle())",
                "Color" => "new Color(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())",
                "Color32" => "new Color32(r.ReadByte(), r.ReadByte(), r.ReadByte(), r.ReadByte())",
                "Rect" => "new Rect(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())",
                "RangeInt" => "new RangeInt(r.ReadInt32(), r.ReadInt32())",
                "enum" => GetEnumElementReadExpression(typeName, enumUnderlyingType),
                "assetRef" =>
                    $"((Func<{typeName}>)(() => {{ int __len = r.ReadInt32(); if (__len <= 0) return {typeName}."
                        + $"Empty; return {typeName}.Parse(Encoding.UTF8.GetString(r.ReadBytes(__len))); }}))()",
                _ => "default",
            };

        private static string GetEnumElementReadExpression(string? typeName, string? enumUnderlyingType)
        {
            string readCall = enumUnderlyingType switch
            {
                "System.Byte" => "r.ReadByte()",
                "System.SByte" => "r.ReadSByte()",
                "System.Int16" => "r.ReadInt16()",
                "System.UInt16" => "r.ReadUInt16()",
                "System.Int32" => "r.ReadInt32()",
                "System.UInt32" => "r.ReadUInt32()",
                "System.Int64" => "r.ReadInt64()",
                "System.UInt64" => "r.ReadUInt64()",
                _ => "r.ReadInt32()",
            };
            return $"({typeName}){readCall}";
        }
    }
}
