// Roslyn incremental source generator that reads .acaciadata files with
// type = "InputActionMapAsset" and emits a strongly-typed Actions.g.cs.

using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    [Generator]
    public class InputActionsGenerator : IIncrementalGenerator
    {
        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            IncrementalValuesProvider<InputActionMapInfo?> provider =
                context.AdditionalTextsProvider
                    .Where(static f => f.Path.EndsWith(".acaciadata"))
                    .Select(static (file, ct) =>
                    {
                        string? text = file.GetText(ct)?.ToString();
                        if (text == null) return null;
                        return ParseInputActionMap(text);
                    })
                    .Where(static info => info != null);

            IncrementalValueProvider<ImmutableArray<InputActionMapInfo?>> collected =
                provider.Collect();

            context.RegisterSourceOutput(collected, static (spc, items) =>
            {
                List<InputActionMapInfo> maps = new List<InputActionMapInfo>();
                foreach (InputActionMapInfo? item in items)
                {
                    if (item != null)
                    {
                        maps.Add(item);
                    }
                }

                if (maps.Count > 0)
                {
                    spc.AddSource("Actions.g.cs",
                        SourceText.From(BuildActions(maps), Encoding.UTF8));
                }
            });
        }

        private static InputActionMapInfo? ParseInputActionMap(string toml)
        {
            string? typeName = null;
            foreach (string line in toml.Split('\n'))
            {
                string trimmed = line.Trim();
                if (TryReadStringAssignment(trimmed, "type", out string? value))
                {
                    typeName = value;
                    break;
                }
            }

            if (typeName != "InputActionMapAsset") return null;

            var actionMaps = new Dictionary<string, List<InputActionInfo>>();
            var valueTypes = new Dictionary<string, InputValueTypeInfo>();
            string? currentMap = null;
            string? currentAction = null;
            string? currentActionType = null;
            string? currentActionValue = null;
            string? currentValueType = null;

            void FlushAction()
            {
                if (currentMap == null || currentAction == null)
                {
                    return;
                }

                string actionType = currentActionType ?? "PassThrough";
                string valueType = currentActionValue ?? currentActionType ?? "None";
                if (!actionMaps.TryGetValue(currentMap, out List<InputActionInfo>? list))
                {
                    list = new List<InputActionInfo>();
                    actionMaps[currentMap] = list;
                }
                list.Add(new InputActionInfo(currentAction, actionType, valueType));

                currentAction = null;
                currentActionType = null;
                currentActionValue = null;
            }

            foreach (string line in toml.Split('\n'))
            {
                string trimmed = line.Trim();

                if (trimmed.StartsWith("[maps.") && !trimmed.StartsWith("[["))
                {
                    FlushAction();
                    currentValueType = null;

                    string inner = trimmed.TrimStart('[').TrimEnd(']').Trim();
                    string[] parts = inner.Split('.');
                    if (parts.Length == 4 &&
                        parts[0] == "maps" &&
                        parts[2] == "actions")
                    {
                        currentMap = parts[1];
                        currentAction = parts[3];
                        currentActionType = null;
                        currentActionValue = null;
                    }
                    else
                    {
                        currentAction = null;
                    }
                    continue;
                }

                if (trimmed.StartsWith("[valueTypes.") && !trimmed.StartsWith("[["))
                {
                    FlushAction();

                    string inner = trimmed.TrimStart('[').TrimEnd(']').Trim();
                    string[] parts = inner.Split('.');
                    currentValueType = parts.Length == 2 ? parts[1] : null;
                    if (currentValueType != null && !valueTypes.ContainsKey(currentValueType))
                    {
                        valueTypes[currentValueType] = new InputValueTypeInfo(currentValueType);
                    }
                    continue;
                }

                if (trimmed.StartsWith("[") && !trimmed.StartsWith("[["))
                {
                    FlushAction();
                    currentValueType = null;
                    continue;
                }

                if (currentAction != null && currentMap != null)
                {
                    if (TryReadStringAssignment(trimmed, "type", out string? actionType))
                    {
                        currentActionType = actionType;
                    }
                    else if (TryReadStringAssignment(trimmed, "value", out string? valueType))
                    {
                        currentActionValue = valueType;
                    }
                    continue;
                }

                if (currentValueType != null && valueTypes.TryGetValue(currentValueType, out InputValueTypeInfo? info))
                {
                    foreach (InputValueFieldInfo field in ParseInlineFields(trimmed))
                    {
                        info.AddField(field);
                    }
                }
            }

            FlushAction();

            if (actionMaps.Count == 0) return null;
            return new InputActionMapInfo(actionMaps, valueTypes.Values.ToList());
        }

        private static bool TryReadStringAssignment(string line, string key, out string? value)
        {
            value = null;
            if (!line.StartsWith(key) || !line.Contains("=") || !line.Contains("\""))
            {
                return false;
            }

            string beforeEquals = line.Substring(0, line.IndexOf('=')).Trim();
            if (beforeEquals != key)
            {
                return false;
            }

            int q1 = line.IndexOf('"');
            int q2 = line.LastIndexOf('"');
            if (q1 < 0 || q2 <= q1)
            {
                return false;
            }

            value = line.Substring(q1 + 1, q2 - q1 - 1);
            return true;
        }

        private static IEnumerable<InputValueFieldInfo> ParseInlineFields(string line)
        {
            int offset = 0;
            while (offset < line.Length)
            {
                int start = line.IndexOf('{', offset);
                if (start < 0)
                {
                    yield break;
                }

                int end = line.IndexOf('}', start + 1);
                if (end < 0)
                {
                    yield break;
                }

                string body = line.Substring(start + 1, end - start - 1);
                if (TryReadInlineString(body, "name", out string? name) &&
                    TryReadInlineString(body, "type", out string? type) &&
                    name != null &&
                    type != null)
                {
                    yield return new InputValueFieldInfo(name, type);
                }

                offset = end + 1;
            }
        }

        private static bool TryReadInlineString(string body, string key, out string? value)
        {
            value = null;
            string token = key + " ";
            int keyIndex = body.IndexOf(token);
            if (keyIndex < 0)
            {
                token = key + "=";
                keyIndex = body.IndexOf(token);
                if (keyIndex < 0)
                {
                    return false;
                }
            }

            int equals = body.IndexOf('=', keyIndex);
            if (equals < 0)
            {
                return false;
            }

            int q1 = body.IndexOf('"', equals + 1);
            int q2 = q1 >= 0 ? body.IndexOf('"', q1 + 1) : -1;
            if (q1 < 0 || q2 <= q1)
            {
                return false;
            }

            value = body.Substring(q1 + 1, q2 - q1 - 1);
            return true;
        }

        private static string BuildActions(List<InputActionMapInfo> allMaps)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("using System;");
            sb.AppendLine("using System.Buffers.Binary;");
            sb.AppendLine("using System.Numerics;");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            Dictionary<string, InputValueTypeInfo> customTypes = MergeCustomValueTypes(allMaps);
            foreach (InputValueTypeInfo valueType in customTypes.Values.OrderBy(t => t.Name))
            {
                EmitCustomValueStruct(sb, valueType);
                sb.AppendLine();
            }

            sb.AppendLine("    public static class Actions");
            sb.AppendLine("    {");
            if (customTypes.Count > 0)
            {
                EmitGeneratedValueTypes(sb, customTypes.Values.OrderBy(t => t.Name).ToList());
                sb.AppendLine();
            }

            var merged = new Dictionary<string, List<InputActionInfo>>();
            foreach (InputActionMapInfo map in allMaps)
            {
                foreach (var kvp in map.Maps)
                {
                    if (!merged.TryGetValue(kvp.Key, out List<InputActionInfo>? list))
                    {
                        list = new List<InputActionInfo>();
                        merged[kvp.Key] = list;
                    }
                    list.AddRange(kvp.Value);
                }
            }

            foreach (var kvp in merged.OrderBy(k => k.Key))
            {
                string mapName = kvp.Key;
                sb.AppendLine($"        public static class {mapName}");
                sb.AppendLine("        {");
                sb.AppendLine($"            public static InputActionMap Map {{ get; }} = new InputActionMap(\"{mapName}\");");
                sb.AppendLine();

                foreach (InputActionInfo action in kvp.Value.OrderBy(a => a.Name))
                {
                    string managedType = ValueTypeToManagedType(action.ValueType);
                    string descriptor = ValueTypeToDescriptor(action.ValueType);
                    string path = mapName + "/" + action.Name;
                    string fieldName = "s_" + SanitizeIdentifier(action.Name);
                    string propertyName = SanitizeIdentifier(action.Name);
                    sb.AppendLine($"            private static readonly InputAction<{managedType}> {fieldName} = Input.ResolveAction(\"{EscapeString(path)}\", {descriptor});");
                    sb.AppendLine($"            public static InputAction<{managedType}> {propertyName} => {fieldName};");
                }

                sb.AppendLine("        }");
            }

            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static Dictionary<string, InputValueTypeInfo> MergeCustomValueTypes(List<InputActionMapInfo> allMaps)
        {
            var customTypes = new Dictionary<string, InputValueTypeInfo>();
            foreach (InputActionMapInfo map in allMaps)
            {
                foreach (InputValueTypeInfo valueType in map.ValueTypes)
                {
                    if (IsBuiltInValueType(valueType.Name))
                    {
                        continue;
                    }

                    if (!customTypes.ContainsKey(valueType.Name))
                    {
                        customTypes[valueType.Name] = valueType;
                    }
                }
            }

            return customTypes;
        }

        private static void EmitCustomValueStruct(StringBuilder sb, InputValueTypeInfo valueType)
        {
            string typeName = SanitizeIdentifier(valueType.Name);
            sb.AppendLine($"    public readonly struct {typeName}");
            sb.AppendLine("    {");

            if (valueType.Fields.Count > 0)
            {
                string parameters = string.Join(", ", valueType.Fields.Select(
                    f => FieldTypeToManagedType(f.Type) + " " + ToParameterName(f.Name)));
                sb.AppendLine($"        public {typeName}({parameters})");
                sb.AppendLine("        {");
                foreach (InputValueFieldInfo field in valueType.Fields)
                {
                    sb.AppendLine($"            {SanitizeIdentifier(field.Name)} = {ToParameterName(field.Name)};");
                }
                sb.AppendLine("        }");
                sb.AppendLine();
            }

            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                sb.AppendLine($"        public {FieldTypeToManagedType(field.Type)} {SanitizeIdentifier(field.Name)} {{ get; }}");
            }

            sb.AppendLine("    }");
        }

        private static void EmitGeneratedValueTypes(StringBuilder sb, IReadOnlyList<InputValueTypeInfo> valueTypes)
        {
            sb.AppendLine("        public static class ValueTypes");
            sb.AppendLine("        {");
            foreach (InputValueTypeInfo valueType in valueTypes)
            {
                string typeName = SanitizeIdentifier(valueType.Name);
                string typeId = TypeIdLiteral(valueType.Name);
                string schemaHash = SchemaHashLiteral(valueType);
                int payloadSize = CustomValueSize(valueType);
                sb.AppendLine($"            public static InputValueType<{typeName}> {typeName} {{ get; }} =");
                sb.AppendLine($"                InputValueType<{typeName}>.Custom(\"{EscapeString(valueType.Name)}\", {typeId}, {schemaHash}, {payloadSize}, TryRead{typeName});");
                sb.AppendLine();
            }

            foreach (InputValueTypeInfo valueType in valueTypes)
            {
                EmitCustomReader(sb, valueType);
                sb.AppendLine();
            }

            sb.AppendLine("            private static float ReadFloat32(ReadOnlySpan<byte> data, int offset) =>");
            sb.AppendLine("                BitConverter.Int32BitsToSingle(BinaryPrimitives.ReadInt32LittleEndian(data.Slice(offset, 4)));");
            sb.AppendLine();
            sb.AppendLine("            private static int ReadInt32(ReadOnlySpan<byte> data, int offset) =>");
            sb.AppendLine("                BinaryPrimitives.ReadInt32LittleEndian(data.Slice(offset, 4));");

            sb.AppendLine("        }");
        }

        private static void EmitCustomReader(StringBuilder sb, InputValueTypeInfo valueType)
        {
            string typeName = SanitizeIdentifier(valueType.Name);
            string typeId = TypeIdLiteral(valueType.Name);
            string schemaHash = SchemaHashLiteral(valueType);
            int size = CustomValueSize(valueType);
            sb.AppendLine($"            private static bool TryRead{typeName}(InputValue value, out {typeName} result)");
            sb.AppendLine("            {");
            if (size > 0)
            {
                sb.AppendLine($"                if (!value.TryGetCustom({typeId}, {schemaHash}, out ReadOnlyMemory<byte> memory) || memory.Length != {size})");
            }
            else
            {
                sb.AppendLine($"                if (!value.TryGetCustom({typeId}, {schemaHash}, out ReadOnlyMemory<byte> memory))");
            }
            sb.AppendLine("                {");
            sb.AppendLine("                    result = default;");
            sb.AppendLine("                    return false;");
            sb.AppendLine("                }");
            if (size > 0)
            {
                sb.AppendLine("                ReadOnlySpan<byte> data = memory.Span;");
            }

            int offset = 0;
            var argumentNames = new List<string>();
            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                string variableName = ToParameterName(field.Name);
                argumentNames.Add(variableName);
                EmitFieldRead(sb, field.Type, variableName, offset);
                offset += FieldSize(field.Type);
            }

            if (argumentNames.Count > 0)
            {
                sb.AppendLine($"                result = new {typeName}({string.Join(", ", argumentNames)});");
            }
            else
            {
                sb.AppendLine($"                result = new {typeName}();");
            }
            sb.AppendLine("                return true;");
            sb.AppendLine("            }");
        }

        private static void EmitFieldRead(StringBuilder sb, string fieldType, string variableName, int offset)
        {
            switch (NormalizeFieldType(fieldType))
            {
                case "bool":
                    sb.AppendLine($"                bool {variableName} = data[{offset}] != 0;");
                    break;
                case "float":
                    sb.AppendLine($"                float {variableName} = ReadFloat32(data, {offset});");
                    break;
                case "int":
                    sb.AppendLine($"                int {variableName} = ReadInt32(data, {offset});");
                    break;
                case "Vector2":
                    sb.AppendLine($"                Vector2 {variableName} = new Vector2(ReadFloat32(data, {offset}), ReadFloat32(data, {offset + 4}));");
                    break;
                case "Vector3":
                    sb.AppendLine($"                Vector3 {variableName} = new Vector3(ReadFloat32(data, {offset}), ReadFloat32(data, {offset + 4}), ReadFloat32(data, {offset + 8}));");
                    break;
                case "Quaternion":
                    sb.AppendLine($"                Quaternion {variableName} = new Quaternion(ReadFloat32(data, {offset}), ReadFloat32(data, {offset + 4}), ReadFloat32(data, {offset + 8}), ReadFloat32(data, {offset + 12}));");
                    break;
                case "InputPose":
                    sb.AppendLine($"                InputPose {variableName} = new InputPose(new Vector3(ReadFloat32(data, {offset}), ReadFloat32(data, {offset + 4}), ReadFloat32(data, {offset + 8})), new Quaternion(ReadFloat32(data, {offset + 12}), ReadFloat32(data, {offset + 16}), ReadFloat32(data, {offset + 20}), ReadFloat32(data, {offset + 24})));");
                    break;
                default:
                    sb.AppendLine($"                InputValue {variableName} = InputValue.None;");
                    break;
            }
        }

        private static string ValueTypeToManagedType(string valueType)
        {
            switch (valueType)
            {
                case "Button": return "bool";
                case "Axis": return "float";
                case "Vector2": return "Vector2";
                case "Vector3": return "Vector3";
                case "Quaternion": return "Quaternion";
                case "Pose": return "InputPose";
                case "None":
                case "PassThrough":
                case "InputValue": return "InputValue";
                default: return SanitizeIdentifier(valueType);
            }
        }

        private static string ValueTypeToDescriptor(string valueType)
        {
            switch (valueType)
            {
                case "Button": return "InputTypes.Button";
                case "Axis": return "InputTypes.Axis";
                case "Vector2": return "InputTypes.Vector2";
                case "Vector3": return "InputTypes.Vector3";
                case "Quaternion": return "InputTypes.Quaternion";
                case "Pose": return "InputTypes.Pose";
                case "None":
                case "PassThrough":
                case "InputValue": return "InputTypes.Value";
                default: return "Actions.ValueTypes." + SanitizeIdentifier(valueType);
            }
        }

        private static bool IsBuiltInValueType(string valueType)
        {
            switch (valueType)
            {
                case "None":
                case "Button":
                case "Axis":
                case "Vector2":
                case "Vector3":
                case "Quaternion":
                case "Pose":
                case "PassThrough":
                case "InputValue":
                    return true;
                default:
                    return false;
            }
        }

        private static string FieldTypeToManagedType(string fieldType)
        {
            switch (NormalizeFieldType(fieldType))
            {
                case "bool": return "bool";
                case "float": return "float";
                case "int": return "int";
                case "Vector2": return "Vector2";
                case "Vector3": return "Vector3";
                case "Quaternion": return "Quaternion";
                case "InputPose": return "InputPose";
                default: return "InputValue";
            }
        }

        private static string NormalizeFieldType(string fieldType)
        {
            switch (fieldType)
            {
                case "Button":
                case "bool":
                case "Boolean":
                    return "bool";
                case "Axis":
                case "float":
                case "Single":
                    return "float";
                case "int":
                case "Int32":
                    return "int";
                case "Vector2":
                    return "Vector2";
                case "Vector3":
                    return "Vector3";
                case "Quaternion":
                    return "Quaternion";
                case "Pose":
                case "InputPose":
                    return "InputPose";
                default:
                    return "InputValue";
            }
        }

        private static int CustomValueSize(InputValueTypeInfo valueType)
        {
            int size = 0;
            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                size += FieldSize(field.Type);
            }
            return size;
        }

        private static int FieldSize(string fieldType)
        {
            switch (NormalizeFieldType(fieldType))
            {
                case "bool": return 1;
                case "float": return 4;
                case "int": return 4;
                case "Vector2": return 8;
                case "Vector3": return 12;
                case "Quaternion": return 16;
                case "InputPose": return 28;
                default: return 0;
            }
        }

        private static string TypeIdLiteral(string name)
        {
            byte[] bytes = Encoding.UTF8.GetBytes("Acacia.InputValueType:" + name);
            ulong hash = XxHash64.Hash(bytes);
            return hash + "UL";
        }

        private static string SchemaHashLiteral(InputValueTypeInfo valueType)
        {
            List<byte> bytes = new List<byte>();
            bytes.AddRange(Encoding.UTF8.GetBytes("Acacia.InputValueSchema:" + valueType.Name));
            foreach (InputValueFieldInfo field in valueType.Fields)
            {
                bytes.Add(0);
                bytes.AddRange(Encoding.UTF8.GetBytes(field.Name));
                bytes.Add((byte)':');
                bytes.AddRange(Encoding.UTF8.GetBytes(NormalizeFieldType(field.Type)));
            }
            ulong hash = XxHash64.Hash(bytes.ToArray());
            return hash + "UL";
        }

        private static string ToParameterName(string name)
        {
            string identifier = SanitizeIdentifier(name);
            if (identifier.Length == 0)
            {
                return "_";
            }
            return char.ToLowerInvariant(identifier[0]) + identifier.Substring(1);
        }

        private static string SanitizeIdentifier(string value)
        {
            if (string.IsNullOrEmpty(value))
            {
                return "_";
            }

            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < value.Length; i++)
            {
                char c = value[i];
                bool valid = i == 0
                    ? c == '_' || char.IsLetter(c)
                    : c == '_' || char.IsLetterOrDigit(c);
                sb.Append(valid ? c : '_');
            }

            if (sb.Length == 0 || char.IsDigit(sb[0]))
            {
                sb.Insert(0, '_');
            }

            return sb.ToString();
        }

        private static string EscapeString(string value)
        {
            return value.Replace("\\", "\\\\").Replace("\"", "\\\"");
        }
    }

    internal sealed class InputActionMapInfo
    {
        public Dictionary<string, List<InputActionInfo>> Maps { get; }
        public IReadOnlyList<InputValueTypeInfo> ValueTypes { get; }

        public InputActionMapInfo(
            Dictionary<string, List<InputActionInfo>> maps,
            IReadOnlyList<InputValueTypeInfo> valueTypes)
        {
            Maps = maps;
            ValueTypes = valueTypes;
        }
    }

    internal sealed class InputActionInfo
    {
        public string Name { get; }
        public string ActionType { get; }
        public string ValueType { get; }

        public InputActionInfo(string name, string actionType, string valueType)
        {
            Name = name;
            ActionType = actionType;
            ValueType = valueType;
        }
    }

    internal sealed class InputValueTypeInfo
    {
        private readonly List<InputValueFieldInfo> _fields = new List<InputValueFieldInfo>();

        public InputValueTypeInfo(string name)
        {
            Name = name;
        }

        public string Name { get; }
        public IReadOnlyList<InputValueFieldInfo> Fields { get { return _fields; } }

        public void AddField(InputValueFieldInfo field)
        {
            if (!_fields.Any(f => f.Name == field.Name))
            {
                _fields.Add(field);
            }
        }
    }

    internal sealed class InputValueFieldInfo
    {
        public InputValueFieldInfo(string name, string type)
        {
            Name = name;
            Type = type;
        }

        public string Name { get; }
        public string Type { get; }
    }
}
