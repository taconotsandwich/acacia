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
                    ReportFixedStepDiagnostics(spc, asset);
                }
            });
        }

        internal static InputActionMapInfo? ParseInputActionMap(string path, string toml)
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
            // True only inside an action's own table: keys under its
            // [[...bindings]] tables, such as a binding's `id`, are not the action's.
            bool readingAction = false;
            var valueTypes = new Dictionary<string, InputValueTypeInfo>();
            string? currentMap = null;
            string? currentAction = null;
            string? currentActionType = null;
            string? currentActionValue = null;
            string? currentActionId = null;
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
                list.Add(new InputActionInfo(currentAction, actionType, valueType, currentActionId));

                currentAction = null;
                currentActionType = null;
                currentActionValue = null;
                currentActionId = null;
            }

            foreach (string line in toml.Split('\n'))
            {
                string trimmed = line.Trim();
                if (trimmed.StartsWith("["))
                {
                    readingMap = false;
                    readingAction = false;
                }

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
                        currentActionId = null;
                        readingAction = true;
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

                if (readingAction && currentAction != null && currentMap != null)
                {
                    if (GeneratorToml.TryReadStringAssignment(trimmed, "type", out string? actionType))
                    {
                        currentActionType = actionType;
                    }
                    else if (GeneratorToml.TryReadStringAssignment(trimmed, "value", out string? valueType))
                    {
                        currentActionValue = valueType;
                    }
                    else if (GeneratorToml.TryReadStringAssignment(trimmed, "id", out string? actionKey))
                    {
                        currentActionId = actionKey;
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
            sb.AppendLine($"    /// <summary>The actions of {XmlEscape(asset.Name)} for one user. Take them with <see cref=\"For\"/>.</summary>");
            sb.AppendLine($"    public readonly struct {typeName} : IEquatable<{typeName}>");
            sb.AppendLine("    {");
            sb.AppendLine("        private readonly InputUser _user;");
            sb.AppendLine();
            sb.AppendLine($"        private {typeName}(InputUser user) => _user = user;");
            sb.AppendLine();
            sb.AppendLine("        /// <summary>The controls that read for <paramref name=\"user\"/>.</summary>");
            sb.AppendLine($"        public static {typeName} For(InputUser user) => new {typeName}(user);");
            sb.AppendLine();
            sb.AppendLine("        /// <summary>The user these controls read for.</summary>");
            sb.AppendLine("        public InputUser User => _user;");
            sb.AppendLine();
            sb.AppendLine("        /// <summary>Whether the user exists.</summary>");
            sb.AppendLine("        public bool IsValid => _user.IsValid;");
            sb.AppendLine();
            sb.AppendLine($"        public bool Equals({typeName} other) => _user.Equals(other._user);");
            sb.AppendLine($"        public override bool Equals(object obj) => obj is {typeName} other && Equals(other);");
            sb.AppendLine("        public override int GetHashCode() => _user.GetHashCode();");
            sb.AppendLine($"        public static bool operator ==({typeName} left, {typeName} right) => left.Equals(right);");
            sb.AppendLine($"        public static bool operator !=({typeName} left, {typeName} right) => !left.Equals(right);");
            sb.AppendLine();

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
                string mapKey = asset.MapKeys.TryGetValue(kvp.Key, out string? key) ? key : kvp.Key;
                bool fixedStep = FixedStepBlocker(asset, mapName, kvp.Value) == null;
                sb.AppendLine();
                sb.AppendLine($"        public {mapStruct} {mapName} => new {mapStruct}(_user);");
                sb.AppendLine();
                sb.AppendLine($"        public readonly struct {mapStruct}");
                sb.AppendLine("        {");
                sb.AppendLine("            private readonly InputUser _user;");
                sb.AppendLine();
                sb.AppendLine($"            internal {mapStruct}(InputUser user) => _user = user;");
                foreach (InputActionInfo action in kvp.Value.OrderBy(a => a.Name, System.StringComparer.Ordinal))
                {
                    string managedType = ValueTypeToManagedType(action.ValueType);
                    string descriptor = ValueTypeToDescriptor(action.ValueType);
                    string path = kvp.Key + "/" + action.Name;
                    string actionKey = action.Key ?? mapKey + "/" + action.Name;
                    ulong actionId = XxHash64.Hash(Encoding.UTF8.GetBytes(actionKey));
                    string propertyName = SanitizeIdentifier(action.Name);
                    sb.AppendLine();
                    sb.AppendLine($"            public InputAction<{managedType}> {propertyName} =>");
                    sb.AppendLine($"                HandleAccess<{managedType}>.Create(_user, 0x{actionId:X16}UL, \"{EscapeString(path)}\", {descriptor});");
                }
                if (fixedStep)
                {
                    ulong mapId = XxHash64.Hash(Encoding.UTF8.GetBytes(mapKey));
                    EmitFixedStepEvent(sb, mapName, kvp.Key, mapId, mapKey, kvp.Value);
                }
                sb.AppendLine("        }");
                if (fixedStep)
                {
                    EmitFixedStepFrame(sb, asset, mapName, kvp.Value);
                }
            }

            sb.AppendLine();
            sb.AppendLine("        private static class HandleAccess<T>");
            sb.AppendLine("        {");
            sb.AppendLine("            [System.Runtime.CompilerServices.UnsafeAccessor(System.Runtime.CompilerServices.UnsafeAccessorKind.Constructor)]");
            sb.AppendLine("            internal static extern InputAction<T> Create(InputUser user, ulong id, string path, InputValueType<T> valueType);");
            sb.AppendLine("        }");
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
        /// <summary>The action's `id` key, or null for "&lt;map key&gt;/&lt;name&gt;".</summary>
        public string? Key { get; }

        public InputActionInfo(string name, string actionType, string valueType, string? key)
        {
            Name = name;
            ActionType = actionType;
            ValueType = valueType;
            Key = key;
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
