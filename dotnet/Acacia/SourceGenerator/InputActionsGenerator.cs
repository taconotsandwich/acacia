// Roslyn incremental source generator that reads .acaciadata files with
// type = "InputActionMapAsset" and emits one controls struct per asset, named
// after the asset file, in the asset's `namespace` or the project namespace.
// The project's control schemes come from its input settings (.Schemes.cs).

using System.Collections.Generic;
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
                        return ParseInputActionMap(file.Path, text);
                    })
                    .Where(static info => info != null);

            // An asset without a `namespace` key lands in the project's own
            // namespace, which MSBuild surfaces as build_property.RootNamespace.
            IncrementalValueProvider<string> namespaceProvider =
                context.AnalyzerConfigOptionsProvider.Select(
                    static (options, _) => GeneratorNaming.ProjectNamespace(options));

            RegisterControlSchemes(context, namespaceProvider);

            context.RegisterSourceOutput(provider.Collect().Combine(namespaceProvider), static (spc, input) =>
            {
                var hintNames = new HashSet<string>();
                foreach (InputActionMapInfo? asset in input.Left.OrderBy(a => a!.Path, System.StringComparer.Ordinal))
                {
                    if (asset == null)
                    {
                        continue;
                    }

                    string ns = asset.Namespace ?? input.Right;
                    string typeName = SanitizeIdentifier(asset.Name);
                    // Two assets that claim one type name still both emit, so the
                    // compiler names the duplicate type instead of the generator failing.
                    string hintName = ns + "." + typeName + ".g.cs";
                    for (int i = 2; !hintNames.Add(hintName); i++)
                    {
                        hintName = ns + "." + typeName + "." + i + ".g.cs";
                    }
                    spc.AddSource(hintName, SourceText.From(BuildControls(asset, ns, typeName), Encoding.UTF8));
                }
            });
        }

        private static InputActionMapInfo? ParseInputActionMap(string path, string toml)
        {
            string? typeName = null;
            foreach (string line in toml.Split('\n'))
            {
                string trimmed = line.Trim();
                if (GeneratorToml.TryReadStringAssignment(trimmed, "type", out string? value))
                {
                    typeName = value;
                    break;
                }
            }

            if (typeName != "InputActionMapAsset") return null;

            var actionMaps = new Dictionary<string, List<InputActionInfo>>();
            var mapKeys = new Dictionary<string, string>();
            bool readingMap = false;
            var valueTypes = new Dictionary<string, InputValueTypeInfo>();
            string? currentMap = null;
            string? currentAction = null;
            string? currentActionType = null;
            string? currentActionValue = null;
            string? currentValueType = null;
            string? assetNamespace = null;
            bool inRootTable = true;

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
                if (trimmed.StartsWith("["))
                    readingMap = false;

                if (trimmed.StartsWith("["))
                {
                    inRootTable = false;
                }
                else if (inRootTable)
                {
                    if (GeneratorToml.TryReadStringAssignment(trimmed, "namespace", out string? declaredNamespace)
                        && declaredNamespace != null)
                    {
                        assetNamespace = GeneratorNaming.SanitizeNamespace(declaredNamespace);
                    }
                    continue;
                }

                if (trimmed.StartsWith("[maps.") && !trimmed.StartsWith("[["))
                {
                    FlushAction();
                    currentValueType = null;

                    string inner = trimmed.TrimStart('[').TrimEnd(']').Trim();
                    string[] parts = inner.Split('.');
                    if (parts.Length == 2 && parts[0] == "maps")
                    {
                        currentMap = parts[1];
                        currentAction = null;
                        readingMap = true;
                        if (!actionMaps.ContainsKey(currentMap))
                            actionMaps[currentMap] = new List<InputActionInfo>();
                    }
                    else if (parts.Length == 4 &&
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

                if (readingMap && currentMap != null &&
                    GeneratorToml.TryReadStringAssignment(trimmed, "id", out string? mapKey))
                {
                    mapKeys[currentMap] = mapKey!;
                    continue;
                }

                if (currentAction != null && currentMap != null)
                {
                    if (GeneratorToml.TryReadStringAssignment(trimmed, "type", out string? actionType))
                    {
                        currentActionType = actionType;
                    }
                    else if (GeneratorToml.TryReadStringAssignment(trimmed, "value", out string? valueType))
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
            return new InputActionMapInfo(
                path,
                System.IO.Path.GetFileNameWithoutExtension(path),
                assetNamespace,
                actionMaps,
                mapKeys,
                valueTypes.Values.ToList());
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

        private static string BuildControls(InputActionMapInfo asset, string ns, string typeName)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("using System;");
            sb.AppendLine("using System.Buffers.Binary;");
            sb.AppendLine("using System.Numerics;");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine();
            sb.AppendLine($"namespace {ns}");
            sb.AppendLine("{");
            sb.AppendLine($"    public readonly struct {typeName}");
            sb.AppendLine("    {");

            List<InputValueTypeInfo> customTypes = asset.ValueTypes
                .Where(t => !IsBuiltInValueType(t.Name))
                .OrderBy(t => t.Name, System.StringComparer.Ordinal)
                .ToList();
            foreach (InputValueTypeInfo valueType in customTypes)
            {
                EmitCustomValueStruct(sb, valueType);
                sb.AppendLine();
            }
            if (customTypes.Count > 0)
            {
                EmitGeneratedValueTypes(sb, customTypes);
                sb.AppendLine();
            }

            List<KeyValuePair<string, List<InputActionInfo>>> maps = asset.Maps
                .OrderBy(k => k.Key, System.StringComparer.Ordinal)
                .ToList();
            sb.AppendLine("        public static class Maps");
            sb.AppendLine("        {");
            sb.AppendLine("            [System.Runtime.CompilerServices.UnsafeAccessor(System.Runtime.CompilerServices.UnsafeAccessorKind.Constructor)]");
            sb.AppendLine("            private static extern InputActionMap CreateMap(ulong id, string name);");
            foreach (var kvp in maps)
            {
                string mapKey = asset.MapKeys.TryGetValue(kvp.Key, out string? key) ? key : kvp.Key;
                ulong mapId = XxHash64.Hash(Encoding.UTF8.GetBytes(mapKey));
                sb.AppendLine($"            public static InputActionMap {SanitizeIdentifier(kvp.Key)} {{ get; }} = CreateMap(0x{mapId:X16}UL, \"{EscapeString(kvp.Key)}\");");
            }
            sb.AppendLine("        }");

            foreach (var kvp in maps)
            {
                string mapName = SanitizeIdentifier(kvp.Key);
                string mapStruct = mapName + "Actions";
                sb.AppendLine();
                sb.AppendLine($"        public {mapStruct} {mapName} => default;");
                sb.AppendLine();
                sb.AppendLine($"        public readonly struct {mapStruct}");
                sb.AppendLine("        {");
                foreach (InputActionInfo action in kvp.Value.OrderBy(a => a.Name, System.StringComparer.Ordinal))
                {
                    string managedType = ValueTypeToManagedType(action.ValueType);
                    string descriptor = ValueTypeToDescriptor(action.ValueType);
                    string path = kvp.Key + "/" + action.Name;
                    string fieldName = "s_" + SanitizeIdentifier(action.Name);
                    string propertyName = SanitizeIdentifier(action.Name);
                    sb.AppendLine($"            private static readonly InputAction<{managedType}> {fieldName} = global::Acacia.Engine.Input.ResolveAction(\"{EscapeString(path)}\", {descriptor});");
                    sb.AppendLine($"            public InputAction<{managedType}> {propertyName} => {fieldName};");
                }
                sb.AppendLine("        }");
            }

            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }
    }

    internal sealed class InputActionMapInfo
    {
        /// <summary>The asset's path, which orders the generated sources.</summary>
        public string Path { get; }
        /// <summary>The asset's file name without extension; names the controls struct.</summary>
        public string Name { get; }
        /// <summary>The asset's sanitized `namespace` key, or null for the project namespace.</summary>
        public string? Namespace { get; }
        public Dictionary<string, List<InputActionInfo>> Maps { get; }
        public IReadOnlyDictionary<string, string> MapKeys { get; }
        public IReadOnlyList<InputValueTypeInfo> ValueTypes { get; }

        public InputActionMapInfo(
            string path,
            string name,
            string? ns,
            Dictionary<string, List<InputActionInfo>> maps,
            IReadOnlyDictionary<string, string> mapKeys,
            IReadOnlyList<InputValueTypeInfo> valueTypes)
        {
            Path = path;
            Name = name;
            Namespace = ns;
            Maps = maps;
            MapKeys = mapKeys;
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
