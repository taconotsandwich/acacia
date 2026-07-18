using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;
using Microsoft.CodeAnalysis.Text;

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

        private static bool IsComplexCategory(string category)
        {
            return category == "array" || category == "list" || category == "dictionary" || category == "data" || category == "serializable"
                || category == "nodeRef" || category == "componentRef" || category == "assetRefBare";
        }

        private static string GetWriteExpression(string varName, SerializableFieldInfo f)
        {
            string valueExpr = GetFieldValueExpression(varName, f);
            switch (f.Category)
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
                    return $"tw.Write({valueExpr})";
                case "sbyte":
                    return $"tw.Write({valueExpr})";
                case "char":
                    return $"tw.Write((ushort){valueExpr})";
                case "string":
                    return $"{{ var s = {valueExpr}; if (s == null) {{ tw.Write(-1); }} else {{ var sb = Encoding.UTF8.GetBytes(s); tw.Write(sb.Length); tw.Write(sb); }} }}";
                case "Vector2":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); }}";
                case "Vector3":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Z); }}";
                case "Vector4":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Z); tw.Write(v.W); }}";
                case "Quaternion":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Z); tw.Write(v.W); }}";
                case "Matrix4x4":
                    return $"{{ var m = {valueExpr}; tw.Write(m.M11); tw.Write(m.M12); tw.Write(m.M13); tw.Write(m.M14); tw.Write(m.M21); tw.Write(m.M22); tw.Write(m.M23); tw.Write(m.M24); tw.Write(m.M31); tw.Write(m.M32); tw.Write(m.M33); tw.Write(m.M34); tw.Write(m.M41); tw.Write(m.M42); tw.Write(m.M43); tw.Write(m.M44); }}";
                case "Color":
                    return $"{{ var v = {valueExpr}; tw.Write(v.R); tw.Write(v.G); tw.Write(v.B); tw.Write(v.A); }}";
                case "Color32":
                    return $"{{ var v = {valueExpr}; tw.Write(v.R); tw.Write(v.G); tw.Write(v.B); tw.Write(v.A); }}";
                case "Rect":
                    return $"{{ var v = {valueExpr}; tw.Write(v.X); tw.Write(v.Y); tw.Write(v.Width); tw.Write(v.Height); }}";
                case "RangeInt":
                    return $"{{ var v = {valueExpr}; tw.Write(v.Start); tw.Write(v.Length); }}";
                case "enum":
                    return GetEnumWriteExpression(varName, f);
                case "assetRef":
                    return $"{{ var __assetId = {valueExpr}.Id.ToString(); var __bytes = Encoding.UTF8.GetBytes(__assetId); tw.Write(__bytes.Length); tw.Write(__bytes); }}";
                default:
                    return $"{{ }}";
            }
        }

        private static string GetEnumWriteExpression(string varName, SerializableFieldInfo f)
        {
            string valueExpr = GetFieldValueExpression(varName, f);
            switch (f.EnumUnderlyingType)
            {
                case "System.Byte": return $"tw.Write((byte){valueExpr})";
                case "System.SByte": return $"tw.Write((sbyte){valueExpr})";
                case "System.Int16": return $"tw.Write((short){valueExpr})";
                case "System.UInt16": return $"tw.Write((ushort){valueExpr})";
                case "System.Int32": return $"tw.Write((int){valueExpr})";
                case "System.UInt32": return $"tw.Write((uint){valueExpr})";
                case "System.Int64": return $"tw.Write((long){valueExpr})";
                case "System.UInt64": return $"tw.Write((ulong){valueExpr})";
                default: return $"tw.Write((int){valueExpr})";
            }
        }

        private static string GetReadExpression(SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "int": return "r.ReadInt32()";
                case "float": return "r.ReadSingle()";
                case "double": return "r.ReadDouble()";
                case "bool": return "r.ReadBoolean()";
                case "long": return "r.ReadInt64()";
                case "byte": return "r.ReadByte()";
                case "sbyte": return "r.ReadSByte()";
                case "char": return "(char)r.ReadUInt16()";
                case "short": return "r.ReadInt16()";
                case "ushort": return "r.ReadUInt16()";
                case "uint": return "r.ReadUInt32()";
                case "ulong": return "r.ReadUInt64()";
                case "string":
                    return "((Func<string?>)(() => { int slen = r.ReadInt32(); if (slen < 0) return null; if (slen == 0) return \"\"; return Encoding.UTF8.GetString(r.ReadBytes(slen)); }))()";
                case "Vector2": return "new Vector2(r.ReadSingle(), r.ReadSingle())";
                case "Vector3": return "new Vector3(r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Vector4": return "new Vector4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Quaternion": return "new Quaternion(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Matrix4x4":
                    return "new Matrix4x4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color": return "new Color(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color32": return "new Color32(r.ReadByte(), r.ReadByte(), r.ReadByte(), r.ReadByte())";
                case "Rect": return "new Rect(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "RangeInt": return "new RangeInt(r.ReadInt32(), r.ReadInt32())";
                case "enum": return GetEnumReadExpression(f);
                case "assetRef":
                    return $"((Func<{f.TypeName}>)(() => {{ int __len = r.ReadInt32(); if (__len <= 0) return {f.TypeName}.Empty; return {f.TypeName}.Parse(Encoding.UTF8.GetString(r.ReadBytes(__len))); }}))()";
                default: return "default";
            }
        }

        private static string GetEnumReadExpression(SerializableFieldInfo f)
        {
            string readCall;
            switch (f.EnumUnderlyingType)
            {
                case "System.Byte": readCall = "r.ReadByte()"; break;
                case "System.SByte": readCall = "r.ReadSByte()"; break;
                case "System.Int16": readCall = "r.ReadInt16()"; break;
                case "System.UInt16": readCall = "r.ReadUInt16()"; break;
                case "System.Int32": readCall = "r.ReadInt32()"; break;
                case "System.UInt32": readCall = "r.ReadUInt32()"; break;
                case "System.Int64": readCall = "r.ReadInt64()"; break;
                case "System.UInt64": readCall = "r.ReadUInt64()"; break;
                default: readCall = "r.ReadInt32()"; break;
            }
            return $"({f.TypeName}){readCall}";
        }

        /// <summary>
        /// Returns the write expression for a single element value given its category and a variable expression.
        /// The expression writes the raw value to "tw" (no field name or length prefix).
        /// </summary>
        private static string GetElementWriteExpression(string varExpr, string? category, string? typeName, string? enumUnderlyingType)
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
                    return $"{{ var __s = {varExpr}; if (__s == null) {{ tw.Write(-1); }} else {{ var __sb = Encoding.UTF8.GetBytes(__s); tw.Write(__sb.Length); tw.Write(__sb); }} }}";
                case "Vector2":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); }}";
                case "Vector3":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); }}";
                case "Vector4":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}.W); }}";
                case "Quaternion":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Z); tw.Write({varExpr}.W); }}";
                case "Matrix4x4":
                    return $"{{ var __m = {varExpr}; tw.Write(__m.M11); tw.Write(__m.M12); tw.Write(__m.M13); tw.Write(__m.M14); tw.Write(__m.M21); tw.Write(__m.M22); tw.Write(__m.M23); tw.Write(__m.M24); tw.Write(__m.M31); tw.Write(__m.M32); tw.Write(__m.M33); tw.Write(__m.M34); tw.Write(__m.M41); tw.Write(__m.M42); tw.Write(__m.M43); tw.Write(__m.M44); }}";
                case "Color":
                    return $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}.A); }}";
                case "Color32":
                    return $"{{ tw.Write({varExpr}.R); tw.Write({varExpr}.G); tw.Write({varExpr}.B); tw.Write({varExpr}.A); }}";
                case "Rect":
                    return $"{{ tw.Write({varExpr}.X); tw.Write({varExpr}.Y); tw.Write({varExpr}.Width); tw.Write({varExpr}.Height); }}";
                case "RangeInt":
                    return $"{{ tw.Write({varExpr}.Start); tw.Write({varExpr}.Length); }}";
                case "enum":
                    return GetEnumElementWriteExpression(varExpr, typeName, enumUnderlyingType);
                case "data":
                    return $"{{ var __ed = {varExpr} as Acacia.Engine.AcaciaData; var __eid = __ed?.Id.ToString() ?? \"\"; var __eb = Encoding.UTF8.GetBytes(__eid); tw.Write(__eb.Length); tw.Write(__eb); }}";
                case "assetRef":
                    return $"{{ var __assetId = {varExpr}.Id.ToString(); var __bytes = Encoding.UTF8.GetBytes(__assetId); tw.Write(__bytes.Length); tw.Write(__bytes); }}";
                case "serializable":
                    return $"WriteSerializable_{SanitizeTypeName(typeName ?? "")}(tw, {varExpr})";
                default:
                    return "{ }";
            }
        }

        private static string GetEnumElementWriteExpression(string varExpr, string? typeName, string? enumUnderlyingType)
        {
            switch (enumUnderlyingType)
            {
                case "System.Byte": return $"tw.Write((byte){varExpr})";
                case "System.SByte": return $"tw.Write((sbyte){varExpr})";
                case "System.Int16": return $"tw.Write((short){varExpr})";
                case "System.UInt16": return $"tw.Write((ushort){varExpr})";
                case "System.Int32": return $"tw.Write((int){varExpr})";
                case "System.UInt32": return $"tw.Write((uint){varExpr})";
                case "System.Int64": return $"tw.Write((long){varExpr})";
                case "System.UInt64": return $"tw.Write((ulong){varExpr})";
                default: return $"tw.Write((int){varExpr})";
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
                case "int": return "r.ReadInt32()";
                case "float": return "r.ReadSingle()";
                case "double": return "r.ReadDouble()";
                case "bool": return "r.ReadBoolean()";
                case "long": return "r.ReadInt64()";
                case "byte": return "r.ReadByte()";
                case "sbyte": return "r.ReadSByte()";
                case "char": return "(char)r.ReadUInt16()";
                case "short": return "r.ReadInt16()";
                case "ushort": return "r.ReadUInt16()";
                case "uint": return "r.ReadUInt32()";
                case "ulong": return "r.ReadUInt64()";
                case "string":
                    return "((Func<string?>)(() => { int __slen = r.ReadInt32(); if (__slen < 0) return null; if (__slen == 0) return \"\"; return Encoding.UTF8.GetString(r.ReadBytes(__slen)); }))()";
                case "Vector2": return "new Vector2(r.ReadSingle(), r.ReadSingle())";
                case "Vector3": return "new Vector3(r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Vector4": return "new Vector4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Quaternion": return "new Quaternion(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Matrix4x4":
                    return "new Matrix4x4(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color": return "new Color(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "Color32": return "new Color32(r.ReadByte(), r.ReadByte(), r.ReadByte(), r.ReadByte())";
                case "Rect": return "new Rect(r.ReadSingle(), r.ReadSingle(), r.ReadSingle(), r.ReadSingle())";
                case "RangeInt": return "new RangeInt(r.ReadInt32(), r.ReadInt32())";
                case "enum":
                    return GetEnumElementReadExpression(typeName, enumUnderlyingType);
                case "data":
                    return "((Func<Acacia.Engine.AcaciaData?>)(() => { int __blen = r.ReadInt32(); if (__blen <= 0) return null; string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen)); var __assetRef = Acacia.Engine.AssetRef<Acacia.Engine.AcaciaData>.From(Acacia.Engine.AssetId.Parse(__aid)); return Acacia.Engine.Assets.TryGetLoaded(__assetRef, out Acacia.Engine.AcaciaData? __asset) ? __asset : null; }))()";
                case "assetRef":
                    return $"((Func<{typeName}>)(() => {{ int __len = r.ReadInt32(); if (__len <= 0) return {typeName}.Empty; return {typeName}.Parse(Encoding.UTF8.GetString(r.ReadBytes(__len))); }}))()";
                case "serializable":
                    return $"ReadSerializable_{SanitizeTypeName(typeName ?? "")}(r)";
                default: return "default";
            }
        }

        private static string GetEnumElementReadExpression(string? typeName, string? enumUnderlyingType)
        {
            string readCall;
            switch (enumUnderlyingType)
            {
                case "System.Byte": readCall = "r.ReadByte()"; break;
                case "System.SByte": readCall = "r.ReadSByte()"; break;
                case "System.Int16": readCall = "r.ReadInt16()"; break;
                case "System.UInt16": readCall = "r.ReadUInt16()"; break;
                case "System.Int32": readCall = "r.ReadInt32()"; break;
                case "System.UInt32": readCall = "r.ReadUInt32()"; break;
                case "System.Int64": readCall = "r.ReadInt64()"; break;
                case "System.UInt64": readCall = "r.ReadUInt64()"; break;
                default: readCall = "r.ReadInt32()"; break;
            }
            return $"({typeName}){readCall}";
        }

        private static void EmitComplexWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "array":
                    EmitArrayWriteCode(sb, indent, varName, f);
                    break;
                case "list":
                    EmitListWriteCode(sb, indent, varName, f);
                    break;
                case "dictionary":
                    EmitDictionaryWriteCode(sb, indent, varName, f);
                    break;
                case "data":
                    EmitDataWriteCode(sb, indent, varName, f);
                    break;
                case "serializable":
                    EmitSerializableFieldWriteCode(sb, indent, varName, f);
                    break;
                case "assetRefBare":
                    EmitAssetRefBareWriteCode(sb, indent, varName, f);
                    break;
                case "nodeRef":
                    EmitNodeRefWriteCode(sb, indent, varName, f);
                    break;
                case "componentRef":
                    EmitComponentRefWriteCode(sb, indent, varName, f);
                    break;
            }
        }

        private static void EmitArrayWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string elemWrite = GetElementWriteExpression($"__arr[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __arr = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    if (__arr == null) {{ tw.Write(-1); }}");
            sb.AppendLine($"{indent}    else {{");
            sb.AppendLine($"{indent}        tw.Write(__arr.Length);");
            sb.AppendLine($"{indent}        for (int __i = 0; __i < __arr.Length; __i++)");
            sb.AppendLine($"{indent}            {elemWrite};");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitListWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string elemWrite = GetElementWriteExpression($"__lst[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __lst = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    if (__lst == null) {{ tw.Write(-1); }}");
            sb.AppendLine($"{indent}    else {{");
            sb.AppendLine($"{indent}        tw.Write(__lst.Count);");
            sb.AppendLine($"{indent}        for (int __i = 0; __i < __lst.Count; __i++)");
            sb.AppendLine($"{indent}            {elemWrite};");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitDictionaryWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string keyWrite = GetElementWriteExpression("__kv.Key", f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType);
            string valWrite = GetElementWriteExpression("__kv.Value", f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __d = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    if (__d == null) {{ tw.Write(-1); }}");
            sb.AppendLine($"{indent}    else {{");
            sb.AppendLine($"{indent}        tw.Write(__d.Count);");
            sb.AppendLine($"{indent}        foreach (var __kv in __d) {{");
            sb.AppendLine($"{indent}            {keyWrite};");
            sb.AppendLine($"{indent}            {valWrite};");
            sb.AppendLine($"{indent}        }}");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitSerializableFieldWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            string safeName = SanitizeTypeName(f.TypeName);
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => WriteSerializable_{safeName}(tw, {GetFieldValueExpression(varName, f)}));");
        }

        private static void EmitDataWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __d = {GetFieldValueExpression(varName, f)} as Acacia.Engine.AcaciaData;");
            sb.AppendLine($"{indent}    var __id = __d?.Id.ToString() ?? \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitComplexReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            switch (f.Category)
            {
                case "array":
                    EmitArrayReadCode(sb, indent, f);
                    break;
                case "list":
                    EmitListReadCode(sb, indent, f);
                    break;
                case "dictionary":
                    EmitDictionaryReadCode(sb, indent, f);
                    break;
                case "data":
                    EmitDataReadCode(sb, indent, f);
                    break;
                case "serializable":
                    EmitSerializableFieldReadCode(sb, indent, f);
                    break;
                case "assetRefBare":
                    EmitAssetRefBareReadCode(sb, indent, f);
                    break;
                case "nodeRef":
                    EmitNodeRefReadCode(sb, indent, f);
                    break;
                case "componentRef":
                    EmitComponentRefReadCode(sb, indent, f);
                    break;
            }
        }

        private static void EmitArrayReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string elemRead = GetElementReadExpression(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}int __c = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__c < 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    var __value = new {f.ElementTypeName}[__c];");
            sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
            sb.AppendLine($"{indent}        __value[__i] = {elemRead};");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__value"));
            sb.AppendLine($"{indent}}}");
        }

        private static void EmitListReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string elemRead = GetElementReadExpression(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType);
            sb.AppendLine($"{indent}int __c = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__c < 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    var __value = new System.Collections.Generic.List<{f.ElementTypeName}>(__c);");
            sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
            sb.AppendLine($"{indent}        __value.Add({elemRead});");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__value"));
            sb.AppendLine($"{indent}}}");
        }

        private static void EmitDictionaryReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string keyRead = GetElementReadExpression(f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType);
            string valRead = GetElementReadExpression(f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType);
            sb.AppendLine($"{indent}int __c = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__c < 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    var __value = new System.Collections.Generic.Dictionary<{f.KeyTypeName}, {f.ValueTypeName}>(__c);");
            sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++) {{");
            sb.AppendLine($"{indent}        var __k = {keyRead};");
            sb.AppendLine($"{indent}        var __v = {valRead};");
            sb.AppendLine($"{indent}        __value[__k] = __v;");
            sb.AppendLine($"{indent}    }}");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__value"));
            sb.AppendLine($"{indent}}}");
        }

        private static void EmitSerializableFieldReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            string safeName = SanitizeTypeName(f.TypeName);
            sb.AppendLine(GetSetFieldStatement(indent, "obj", f, $"ReadSerializable_{safeName}(r)"));
        }

        private static void EmitDataReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    var __assetRef = Acacia.Engine.AssetRef<{f.TypeName}>.From(Acacia.Engine.AssetId.Parse(__aid));");
            sb.AppendLine($"{indent}    Acacia.Engine.Assets.TryGetLoaded(__assetRef, out {f.TypeName}? __asset);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__asset"));
            sb.AppendLine($"{indent}}}");
        }

        // ---- Reference field emitters (opaque Guid-as-string, eager-resolved on read) ----

        /// <summary>
        /// Library reference: a bare Asset subclass. Writes the AssetId Guid as a
        /// length-prefixed UTF8 string (empty when unassigned). Mirrors the AcaciaData
        /// "data" path but for any Asset subtype.
        /// </summary>
        private static void EmitAssetRefBareWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __a = {GetFieldValueExpression(varName, f)} as global::Acacia.Engine.Asset;");
            sb.AppendLine($"{indent}    var __id = __a?.Id.ToString() ?? \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitAssetRefBareReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    var __assetRef = global::Acacia.Engine.AssetRef<{f.TypeName}>.From(global::Acacia.Engine.AssetId.Parse(__aid));");
            sb.AppendLine($"{indent}    global::Acacia.Engine.Assets.TryGetLoaded(__assetRef, out {f.TypeName}? __asset);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__asset"));
            sb.AppendLine($"{indent}}}");
        }

        /// <summary>
        /// World reference: a live Node. Writes the node's NodeId Guid as a length-prefixed
        /// UTF8 string (empty when null or not alive). On read, eager-resolves via
        /// World.TryGetNode (or default(Node) when missing/dangling).
        /// </summary>
        private static void EmitNodeRefWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __n = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    var __id = (__n != null && __n.IsAlive) ? __n.Id.Value.ToString() : \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitNodeRefReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "default"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __nid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    global::Acacia.Engine.Node? __node = null;");
            sb.AppendLine($"{indent}    if (System.Guid.TryParse(__nid, out var __g))");
            sb.AppendLine($"{indent}        global::Acacia.Engine.World.TryGetNode(new global::Acacia.Engine.NodeId(__g), out __node);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__node"));
            sb.AppendLine($"{indent}}}");
        }

        /// <summary>
        /// World reference: a component on a node. Writes the OWNING node's NodeId Guid as a
        /// length-prefixed UTF8 string (empty when null or not alive). On read, resolves the
        /// node via World.TryGetNode then node.TryGet&lt;T&gt; (or null when missing/dangling).
        /// </summary>
        private static void EmitComponentRefWriteCode(StringBuilder sb, string indent, string varName, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}WriteField(writer, \"{f.Name}\", tw => {{");
            sb.AppendLine($"{indent}    var __c = {GetFieldValueExpression(varName, f)};");
            sb.AppendLine($"{indent}    var __id = (__c != null && __c.IsAlive) ? __c.Node.Id.Value.ToString() : \"\";");
            sb.AppendLine($"{indent}    var __bytes = Encoding.UTF8.GetBytes(__id);");
            sb.AppendLine($"{indent}    tw.Write(__bytes.Length);");
            sb.AppendLine($"{indent}    tw.Write(__bytes);");
            sb.AppendLine($"{indent}}});");
        }

        private static void EmitComponentRefReadCode(StringBuilder sb, string indent, SerializableFieldInfo f)
        {
            sb.AppendLine($"{indent}int __blen = r.ReadInt32();");
            sb.AppendLine($"{indent}if (__blen <= 0) {{");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "null"));
            sb.AppendLine($"{indent}}}");
            sb.AppendLine($"{indent}else {{");
            sb.AppendLine($"{indent}    string __nid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
            sb.AppendLine($"{indent}    {f.TypeName}? __comp = null;");
            sb.AppendLine($"{indent}    if (System.Guid.TryParse(__nid, out var __g) &&");
            sb.AppendLine($"{indent}        global::Acacia.Engine.World.TryGetNode(new global::Acacia.Engine.NodeId(__g), out var __node) && __node != null)");
            sb.AppendLine($"{indent}        __node.TryGet<{f.TypeName}>(out __comp);");
            sb.AppendLine(GetSetFieldStatement(indent + "    ", "obj", f, "__comp"));
            sb.AppendLine($"{indent}}}");
        }
    }
}
