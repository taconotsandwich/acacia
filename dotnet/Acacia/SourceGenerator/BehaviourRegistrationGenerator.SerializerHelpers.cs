using System.Collections.Generic;
using System.Text;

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
            switch (category)
            {
                case "int":
                case "float":
                case "double":
                case "bool":
                case "long":
                case "byte":
                case "short":
                case "ushort":
                case "uint":
                case "ulong":
                case "sbyte":
                    return $"tw.Write({varExpr})";
                case "char":
                    return $"tw.Write((ushort){varExpr})";
                case "string":
                    return $"{{ var __s = {varExpr}; if (__s == null) {{ tw.Write(-1); }} else {{ var __sb = Encoding."
                        + $"UTF8.GetBytes(__s); tw.Write(__sb.Length); tw.Write(__sb); }} }}";
                case "Vector2":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); }}";
                case "Vector3":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); }}";
                case "Vector4":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}"
                        + $".W); }}";
                case "Quaternion":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}"
                        + $".W); }}";
                case "Matrix4x4":
                    return $"{{ var __m = {varExpr}; tw.Write(__m.M11); tw.Write(__m.M12); tw.Write(__m.M13); tw."
                        + "Write(__m.M14); tw.Write(__m.M21); tw.Write(__m.M22); tw.Write(__m.M23); tw.Write(__m.M24); "
                        + "tw.Write(__m.M31); tw.Write(__m.M32); tw.Write(__m.M33); tw.Write(__m.M34); tw.Write(__m."
                        + $"M41); tw.Write(__m.M42); tw.Write(__m.M43); tw.Write(__m.M44); }}";
                case "Color":
                    return $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}"
                        + $".A); }}";
                case "Color32":
                    return $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}"
                        + $".A); }}";
                case "Rect":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Width); tw."
                        + $"Write({varExpr}.Height); }}";
                case "RangeInt":
                    return $"{{ tw.Write({varExpr}.Start); tw.Write({varExpr}.Length); }}";
                case "enum":
                    return GetEnumElementWriteExpression(varExpr, typeName, enumUnderlyingType);
                case "assetRef":
                    return $"{{ var __assetId = {varExpr}.Id.ToString(); var __bytes = Encoding.UTF8."
                        + $"GetBytes(__assetId); tw.Write(__bytes.Length); tw.Write(__bytes); }}";
                default:
                    return "{ }";
            }
        }

        private static string GetEnumElementWriteExpression(
            string varExpr,
            string? typeName,
            string? enumUnderlyingType
        )
        {
            switch (enumUnderlyingType)
            {
                case "System.Byte":
                    return $"tw.Write((byte){varExpr})";
                case "System.SByte":
                    return $"tw.Write((sbyte){varExpr})";
                case "System.Int16":
                    return $"tw.Write((short){varExpr})";
                case "System.UInt16":
                    return $"tw.Write((ushort){varExpr})";
                case "System.Int32":
                    return $"tw.Write((int){varExpr})";
                case "System.UInt32":
                    return $"tw.Write((uint){varExpr})";
                case "System.Int64":
                    return $"tw.Write((long){varExpr})";
                case "System.UInt64":
                    return $"tw.Write((ulong){varExpr})";
                default:
                    return $"tw.Write((int){varExpr})";
            }
        }

        /// <summary>
        /// Returns the read expression for a single element given its category.
        /// Reads from "r" (BinaryReader). For enum elements, typeName is needed for cast.
        /// </summary>
        private static string GetElementReadExpression(string? category, string? typeName, string? enumUnderlyingType)
        {
            switch (category)
            {
                case "int":
                    return "r.ReadInt32()";
                case "float":
                    return "r.ReadSingle()";
                case "double":
                    return "r.ReadDouble()";
                case "bool":
                    return "r.ReadBoolean()";
                case "long":
                    return "r.ReadInt64()";
                case "byte":
                    return "r.ReadByte()";
                case "sbyte":
                    return "r.ReadSByte()";
                case "char":
                    return "(char)r.ReadUInt16()";
                case "short":
                    return "r.ReadInt16()";
                case "ushort":
                    return "r.ReadUInt16()";
                case "uint":
                    return "r.ReadUInt32()";
                case "ulong":
                    return "r.ReadUInt64()";
                case "string":
                    return "((Func<string?>)(() => { int __slen = r.ReadInt32(); if (__slen < 0) return null; if "
                        + "(__slen == 0) return \"\"; return Encoding.UTF8.GetString(r.ReadBytes(__slen)); }))()";
                case "Vector2":
                    return "new Vector2(r.ReadSingle(), r.ReadSingle())";
                case "Vector3":
                    return "new Vector3(r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Vector4":
                    return "new Vector4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Quaternion":
                    return "new Quaternion(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Matrix4x4":
                    return "new Matrix4x4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r."
                        + "ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle()"
                        + ", r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r."
                        + "ReadSingle())";
                case "Color":
                    return "new Color(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color32":
                    return "new Color32(r.ReadByte(), r.ReadByte(), r.ReadByte(), r.ReadByte())";
                case "Rect":
                    return "new Rect(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "RangeInt":
                    return "new RangeInt(r.ReadInt32(), r.ReadInt32())";
                case "enum":
                    return GetEnumElementReadExpression(typeName, enumUnderlyingType);
                case "assetRef":
                    return $"((Func<{typeName}>)(() => {{ int __len = r.ReadInt32(); if (__len <= 0) return {typeName}."
                        + $"Empty; return {typeName}.Parse(Encoding.UTF8.GetString(r.ReadBytes(__len))); }}))()";
                default:
                    return "default";
            }
        }

        private static string GetEnumElementReadExpression(string? typeName, string? enumUnderlyingType)
        {
            string readCall;
            switch (enumUnderlyingType)
            {
                case "System.Byte":
                    readCall = "r.ReadByte()";
                    break;
                case "System.SByte":
                    readCall = "r.ReadSByte()";
                    break;
                case "System.Int16":
                    readCall = "r.ReadInt16()";
                    break;
                case "System.UInt16":
                    readCall = "r.ReadUInt16()";
                    break;
                case "System.Int32":
                    readCall = "r.ReadInt32()";
                    break;
                case "System.UInt32":
                    readCall = "r.ReadUInt32()";
                    break;
                case "System.Int64":
                    readCall = "r.ReadInt64()";
                    break;
                case "System.UInt64":
                    readCall = "r.ReadUInt64()";
                    break;
                default:
                    readCall = "r.ReadInt32()";
                    break;
            }
            return $"({typeName}){readCall}";
        }
    }
}
