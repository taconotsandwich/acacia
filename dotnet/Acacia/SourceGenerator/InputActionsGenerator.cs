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
    public partial class InputActionsGenerator : IIncrementalGenerator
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
