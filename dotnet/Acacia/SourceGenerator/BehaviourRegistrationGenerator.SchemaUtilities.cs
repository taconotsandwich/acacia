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
        private static string DescriptorIdForKey(string key)
        {
            byte[] namespaceBytes = new byte[]
            {
                0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
                0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8
            };
            byte[] nameBytes = Encoding.UTF8.GetBytes("acacia://descriptor/" + key);
            byte[] input = new byte[namespaceBytes.Length + nameBytes.Length];
            Buffer.BlockCopy(namespaceBytes, 0, input, 0, namespaceBytes.Length);
            Buffer.BlockCopy(nameBytes, 0, input, namespaceBytes.Length, nameBytes.Length);

            byte[] hash;
            using (SHA1 sha1 = SHA1.Create())
            {
                hash = sha1.ComputeHash(input);
            }

            hash[6] = (byte)((hash[6] & 0x0F) | 0x50);
            hash[8] = (byte)((hash[8] & 0x3F) | 0x80);
            return FormatUuid(hash);
        }

        private static string FormatUuid(byte[] bytes)
        {
            StringBuilder sb = new StringBuilder(36);
            for (int i = 0; i < 16; i++)
            {
                if (i == 4 || i == 6 || i == 8 || i == 10)
                    sb.Append('-');
                sb.Append(bytes[i].ToString("x2", CultureInfo.InvariantCulture));
            }
            return sb.ToString();
        }

        private static bool HasFieldAttribute(SerializableFieldInfo field, string kind)
        {
            foreach (FieldAttributeData attribute in field.Attributes)
            {
                if (attribute.Kind == kind)
                    return true;
            }
            return false;
        }

        private static string SchemaAttributeKind(string kind)
        {
            return kind == "AssetReference" ? "FilePath" : kind;
        }

        private static string SchemaAttributeParameterName(string name)
        {
            switch (name)
            {
                case "displayName": return "display_name";
                case "minLines": return "min_lines";
                case "maxLines": return "max_lines";
                case "showAlpha": return "show_alpha";
                case "conditionField": return "field";
                case "assetType": return "filter";
                default: return name;
            }
        }

        private static string DescriptorAttributeParameterName(string name)
        {
            switch (name)
            {
                case "displayName": return "displayName";
                case "minLines": return "minLines";
                case "maxLines": return "maxLines";
                case "showAlpha": return "showAlpha";
                case "conditionField": return "field";
                case "assetType": return "assetType";
                default: return name;
            }
        }

        private static string CSharpLiteralToJson(string literal)
        {
            string value = literal.Trim();
            if (value.StartsWith("\"", StringComparison.Ordinal))
                return value;
            if (value == "true" || value == "false" || value == "null")
                return value;
            if (value.StartsWith("(byte)", StringComparison.Ordinal))
                value = value.Substring("(byte)".Length);
            if (value.EndsWith("f", StringComparison.OrdinalIgnoreCase)
                || value.EndsWith("d", StringComparison.OrdinalIgnoreCase)
                || value.EndsWith("L", StringComparison.Ordinal))
                value = value.Substring(0, value.Length - 1);
            return value;
        }

        private static void AppendJsonProperty(StringBuilder sb, string name, string value)
        {
            AppendJsonPropertyName(sb, name);
            sb.Append(JsonString(value));
        }

        private static void AppendJsonPropertyName(StringBuilder sb, string name)
        {
            sb.Append(JsonString(name));
            sb.Append(':');
        }

        private static string JsonStringArray(IEnumerable<string> values)
        {
            StringBuilder sb = new StringBuilder();
            sb.Append('[');
            bool first = true;
            foreach (string value in values)
            {
                if (!first)
                    sb.Append(',');
                sb.Append(JsonString(value));
                first = false;
            }
            sb.Append(']');
            return sb.ToString();
        }

        private static string JsonString(string value)
        {
            StringBuilder sb = new StringBuilder(value.Length + 2);
            sb.Append('"');
            foreach (char ch in value)
            {
                switch (ch)
                {
                    case '\\': sb.Append("\\\\"); break;
                    case '"': sb.Append("\\\""); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\r': sb.Append("\\r"); break;
                    case '\t': sb.Append("\\t"); break;
                    default:
                        if (char.IsControl(ch))
                        {
                            sb.Append("\\u");
                            sb.Append(((int)ch).ToString("x4", CultureInfo.InvariantCulture));
                        }
                        else
                        {
                            sb.Append(ch);
                        }
                        break;
                }
            }
            sb.Append('"');
            return sb.ToString();
        }

        private static string ToCSharpStringLiteral(string value)
        {
            return "@\"" + value.Replace("\"", "\"\"") + "\"";
        }

        private static string GetSimpleName(string fullyQualifiedName)
        {
            int lastDot = fullyQualifiedName.LastIndexOf('.');
            return lastDot >= 0 ? fullyQualifiedName.Substring(lastDot + 1) : fullyQualifiedName;
        }

        private static string GetNamespaceName(string fullyQualifiedName)
        {
            int lastDot = fullyQualifiedName.LastIndexOf('.');
            return lastDot >= 0 ? fullyQualifiedName.Substring(0, lastDot) : string.Empty;
        }

        private static string DisplayNameFromField(string name)
        {
            if (string.IsNullOrEmpty(name))
                return name;

            StringBuilder sb = new StringBuilder();
            bool previousWasLower = false;
            foreach (char ch in name)
            {
                if (ch == '_' || ch == '-')
                {
                    if (sb.Length > 0 && sb[sb.Length - 1] != ' ')
                        sb.Append(' ');
                    previousWasLower = false;
                    continue;
                }

                if (char.IsUpper(ch) && previousWasLower)
                    sb.Append(' ');
                sb.Append(ch);
                previousWasLower = char.IsLower(ch) || char.IsDigit(ch);
            }

            if (sb.Length == 0)
                return name;

            sb[0] = char.ToUpperInvariant(sb[0]);
            return sb.ToString();
        }

        private static string SanitizeTypeName(string codeTypeName)
        {
            string name = codeTypeName;
            if (name.StartsWith("global::"))
                name = name.Substring("global::".Length);
            return name.Replace(".", "_").Replace("+", "_").Replace("<", "_").Replace(">", "_").Replace(",", "_").Replace(" ", "");
        }

        private static void CollectSerializableTypes(List<SerializableFieldInfo> fields, Dictionary<string, SerializableTypeInfo> collected)
        {
            foreach (var f in fields)
            {
                if (f.Category == "serializable" && f.SubFields != null)
                {
                    if (!collected.ContainsKey(f.TypeName))
                    {
                        collected[f.TypeName] = new SerializableTypeInfo(f.TypeName, f.SubFields);
                        // Recurse into sub-fields
                        CollectSerializableTypes(f.SubFields, collected);
                    }
                }
                // Also check element/key/value sub-fields for collections
                if (f.ElementCategory == "serializable" && f.ElementSubFields != null && f.ElementTypeName != null)
                {
                    if (!collected.ContainsKey(f.ElementTypeName))
                    {
                        collected[f.ElementTypeName] = new SerializableTypeInfo(f.ElementTypeName, f.ElementSubFields);
                        CollectSerializableTypes(f.ElementSubFields, collected);
                    }
                }
                if (f.KeyCategory == "serializable" && f.KeySubFields != null && f.KeyTypeName != null)
                {
                    if (!collected.ContainsKey(f.KeyTypeName))
                    {
                        collected[f.KeyTypeName] = new SerializableTypeInfo(f.KeyTypeName, f.KeySubFields);
                        CollectSerializableTypes(f.KeySubFields, collected);
                    }
                }
                if (f.ValueCategory == "serializable" && f.ValueSubFields != null && f.ValueTypeName != null)
                {
                    if (!collected.ContainsKey(f.ValueTypeName))
                    {
                        collected[f.ValueTypeName] = new SerializableTypeInfo(f.ValueTypeName, f.ValueSubFields);
                        CollectSerializableTypes(f.ValueSubFields, collected);
                    }
                }
            }
        }

        private static void EmitSerializableWriteHelper(StringBuilder sb, SerializableTypeInfo typeInfo, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            string safeName = SanitizeTypeName(typeInfo.CodeTypeName);
            bool isStruct = !typeInfo.CodeTypeName.Contains("?"); // approximate; structs are non-nullable by default
            sb.AppendLine($"        private static void WriteSerializable_{safeName}(BinaryWriter tw, {typeInfo.CodeTypeName}? value)");
            sb.AppendLine("        {");
            sb.AppendLine("            if (value == null) { tw.Write(false); return; }");
            sb.AppendLine("            tw.Write(true);");
            sb.AppendLine($"            tw.Write({typeInfo.SubFields.Count});");
            foreach (var sf in typeInfo.SubFields)
            {
                sb.AppendLine($"            tw.Write(\"{sf.Name}\");");
                EmitSerializableSubFieldWrite(sb, "            ", "value", sf, allTypes);
            }
            sb.AppendLine("        }");
            sb.AppendLine();
        }

        private static void EmitSerializableSubFieldWrite(StringBuilder sb, string indent, string varName, SerializableFieldInfo f, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (f.Category == "serializable")
            {
                string safeName = SanitizeTypeName(f.TypeName);
                sb.AppendLine($"{indent}WriteSerializable_{safeName}(tw, {varName}.{f.Name});");
            }
            else if (f.Category == "array")
            {
                string elemWrite = GetElementWriteExpressionForSub($"__arr[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ var __arr = {varName}.{f.Name};");
                sb.AppendLine($"{indent}  if (__arr == null) {{ tw.Write(-1); }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    tw.Write(__arr.Length);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __arr.Length; __i++)");
                sb.AppendLine($"{indent}        {elemWrite};");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "list")
            {
                string elemWrite = GetElementWriteExpressionForSub($"__lst[__i]", f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ var __lst = {varName}.{f.Name};");
                sb.AppendLine($"{indent}  if (__lst == null) {{ tw.Write(-1); }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    tw.Write(__lst.Count);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __lst.Count; __i++)");
                sb.AppendLine($"{indent}        {elemWrite};");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "dictionary")
            {
                string keyWrite = GetElementWriteExpressionForSub("__kv.Key", f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType, allTypes);
                string valWrite = GetElementWriteExpressionForSub("__kv.Value", f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ var __d = {varName}.{f.Name};");
                sb.AppendLine($"{indent}  if (__d == null) {{ tw.Write(-1); }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    tw.Write(__d.Count);");
                sb.AppendLine($"{indent}    foreach (var __kv in __d) {{");
                sb.AppendLine($"{indent}        {keyWrite};");
                sb.AppendLine($"{indent}        {valWrite};");
                sb.AppendLine($"{indent}    }}");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "data")
            {
                sb.AppendLine($"{indent}{{ var __d = {varName}.{f.Name} as Acacia.Engine.AcaciaData; var __id = __d?.Id.ToString() ?? \"\"; var __bytes = Encoding.UTF8.GetBytes(__id); tw.Write(__bytes.Length); tw.Write(__bytes); }}");
            }
            else
            {
                // Simple value - use element write expression
                string writeExpr = GetElementWriteExpression($"{varName}.{f.Name}", f.Category, f.TypeName, f.EnumUnderlyingType);
                sb.AppendLine($"{indent}{writeExpr};");
            }
        }

        private static string GetElementWriteExpressionForSub(string varExpr, string? category, string? typeName, string? enumUnderlyingType, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (category == "serializable" && typeName != null)
            {
                string safeName = SanitizeTypeName(typeName);
                return $"WriteSerializable_{safeName}(tw, {varExpr})";
            }
            return GetElementWriteExpression(varExpr, category, typeName, enumUnderlyingType);
        }

        private static void EmitSerializableReadHelper(StringBuilder sb, SerializableTypeInfo typeInfo, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            string safeName = SanitizeTypeName(typeInfo.CodeTypeName);
            sb.AppendLine($"        private static {typeInfo.CodeTypeName}? ReadSerializable_{safeName}(BinaryReader r)");
            sb.AppendLine("        {");
            sb.AppendLine("            bool __isNotNull = r.ReadBoolean();");
            sb.AppendLine("            if (!__isNotNull) return null;");
            sb.AppendLine($"            var __obj = new {typeInfo.CodeTypeName}();");
            sb.AppendLine("            int __fc = r.ReadInt32();");
            sb.AppendLine("            for (int __fi = 0; __fi < __fc; __fi++)");
            sb.AppendLine("            {");
            sb.AppendLine("                string __fn = r.ReadString();");
            sb.AppendLine("                switch (__fn)");
            sb.AppendLine("                {");
            foreach (var sf in typeInfo.SubFields)
            {
                sb.AppendLine($"                    case \"{sf.Name}\":");
                EmitSerializableSubFieldRead(sb, "                        ", "__obj", sf, allTypes);
                sb.AppendLine("                        break;");
            }
            sb.AppendLine("                    default: break;");
            sb.AppendLine("                }");
            sb.AppendLine("            }");
            sb.AppendLine("            return __obj;");
            sb.AppendLine("        }");
            sb.AppendLine();
        }

        private static void EmitSerializableSubFieldRead(StringBuilder sb, string indent, string varName, SerializableFieldInfo f, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (f.Category == "serializable")
            {
                string safeName = SanitizeTypeName(f.TypeName);
                sb.AppendLine($"{indent}{varName}.{f.Name} = ReadSerializable_{safeName}(r);");
            }
            else if (f.Category == "array")
            {
                string elemRead = GetElementReadExpressionForSub(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ int __c = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__c < 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = new {f.ElementTypeName}[__c];");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
                sb.AppendLine($"{indent}        {varName}.{f.Name}[__i] = {elemRead};");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "list")
            {
                string elemRead = GetElementReadExpressionForSub(f.ElementCategory, f.ElementTypeName, f.ElementEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ int __c = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__c < 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = new System.Collections.Generic.List<{f.ElementTypeName}>(__c);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++)");
                sb.AppendLine($"{indent}        {varName}.{f.Name}.Add({elemRead});");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "dictionary")
            {
                string keyRead = GetElementReadExpressionForSub(f.KeyCategory, f.KeyTypeName, f.KeyEnumUnderlyingType, allTypes);
                string valRead = GetElementReadExpressionForSub(f.ValueCategory, f.ValueTypeName, f.ValueEnumUnderlyingType, allTypes);
                sb.AppendLine($"{indent}{{ int __c = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__c < 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = new System.Collections.Generic.Dictionary<{f.KeyTypeName}, {f.ValueTypeName}>(__c);");
                sb.AppendLine($"{indent}    for (int __i = 0; __i < __c; __i++) {{");
                sb.AppendLine($"{indent}        var __k = {keyRead};");
                sb.AppendLine($"{indent}        var __v = {valRead};");
                sb.AppendLine($"{indent}        {varName}.{f.Name}[__k] = __v;");
                sb.AppendLine($"{indent}    }}");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else if (f.Category == "data")
            {
                sb.AppendLine($"{indent}{{ int __blen = r.ReadInt32();");
                sb.AppendLine($"{indent}  if (__blen <= 0) {{ {varName}.{f.Name} = null; }}");
                sb.AppendLine($"{indent}  else {{");
                sb.AppendLine($"{indent}    string __aid = Encoding.UTF8.GetString(r.ReadBytes(__blen));");
                sb.AppendLine($"{indent}    var __assetRef = Acacia.Engine.AssetRef<{f.TypeName}>.From(Acacia.Engine.AssetId.Parse(__aid));");
                sb.AppendLine($"{indent}    {varName}.{f.Name} = Acacia.Engine.Assets.TryGetLoaded(__assetRef, out {f.TypeName}? __asset) ? __asset : null;");
                sb.AppendLine($"{indent}  }}");
                sb.AppendLine($"{indent}}}");
            }
            else
            {
                // Simple value
                string readExpr = GetElementReadExpression(f.Category, f.TypeName, f.EnumUnderlyingType);
                sb.AppendLine(GetSetFieldStatement(indent, varName, f, readExpr));
            }
        }

        private static string GetElementReadExpressionForSub(string? category, string? typeName, string? enumUnderlyingType, Dictionary<string, SerializableTypeInfo> allTypes)
        {
            if (category == "serializable" && typeName != null)
            {
                string safeName = SanitizeTypeName(typeName);
                return $"ReadSerializable_{safeName}(r)";
            }
            return GetElementReadExpression(category, typeName, enumUnderlyingType);
        }

        /// <summary>
        /// Returns fields that can be serialized by the generated code.
        /// All classified field categories are now supported, including [Serializable] types.
        /// </summary>
    }
}
