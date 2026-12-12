// Roslyn incremental source generator that reads .acaciadata files with
// type = "InputActionMapAsset" and emits one controls struct per asset, named
// after the asset file, in the asset's `namespace` or the project namespace.
// The project's control schemes come from its input settings (.Schemes.cs).
// A server engine has no InputUser, so a server build gets each asset's
// FixedStep frames alone, which a ServerRpc can take.

using System;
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
            var provider = context.AdditionalTextsProvider
                .Where(static file => file.Path.EndsWith(".acaciadata", StringComparison.OrdinalIgnoreCase) || IsInputSettings(file.Path))
                .Select(static (file, ct) => ReadInputSource(file.Path, file.GetText(ct)?.ToString() ?? ""));

            IncrementalValueProvider<string> namespaceProvider = context.AnalyzerConfigOptionsProvider
                .Select(static (options, _) => GeneratorNaming.ProjectNamespace(options));
            RegisterControlSchemes(context, namespaceProvider);

            IncrementalValueProvider<(bool Input, bool Frames, bool Codec)> engineApi =
                context.CompilationProvider.Select(static (compilation, _) => (
                    compilation.GetTypeByMetadataName("Acacia.Engine.InputUser") is not null,
                    compilation.GetTypeByMetadataName("Acacia.Engine.InputButtonState") is not null
                        && compilation.GetTypeByMetadataName("Acacia.Engine.InputPose") is not null,
                    NetworkingGenerator.HasPostcardCodec(compilation)));

            var controls = provider.Collect().Combine(namespaceProvider)
                .Combine(engineApi.Combine(ServerBuild.Provider(context)));
            context.RegisterSourceOutput(controls, static (spc, input) =>
            {
                var ((inputSources, projectNamespace), ((hasInput, hasFrameTypes, hasCodec), serverBuild)) = input;
                var sources = inputSources.OrderBy(source => source.Path, StringComparer.Ordinal).ToArray();
                var catalog = new InputCatalog();
                foreach (InputSource source in sources)
                {
                    if (source.Error != null) ReportInputError(spc, source, source.Error);
                    try { catalog.Add(source); }
                    catch (FormatException error) { ReportInputError(spc, source, error.Message); }
                }
                var hintNames = new HashSet<string>();
                foreach (InputSource source in sources)
                {
                    if (source.Root == null) continue;
                    try
                    {
                        InputActionMapInfo? asset = ParseInputActionMap(source.Path, source.Root);
                        if (asset == null) continue;
                        if (!hasInput && !serverBuild)
                        {
                            ReportInputError(spc, source,
                                $"Input action map '{source.Path}' requires the acacia-input package.");
                            continue;
                        }
                        string ns = asset.Namespace ?? projectNamespace;
                        string typeName = SanitizeIdentifier(asset.Name);
                        string? generated;
                        if (hasInput)
                        {
                            ValidateInputAsset(asset, source.Root, catalog);
                            generated = BuildControls(asset, ns, typeName, hasCodec);
                        }
                        else
                        {
                            // The bindings are client content, and a server build has no layouts to
                            // check them against.
                            generated = hasFrameTypes ? BuildServerFrames(asset, ns, typeName, hasCodec) : null;
                        }
                        if (generated == null) continue;
                        string hintName = ns + "." + typeName + ".g.cs";
                        for (int i = 2; !hintNames.Add(hintName); i++)
                            hintName = ns + "." + typeName + "." + i + ".g.cs";
                        spc.AddSource(hintName, SourceText.From(generated, Encoding.UTF8));
                        if (hasInput) ReportFixedStepDiagnostics(spc, asset);
                    }
                    catch (FormatException error)
                    {
                        ReportInputError(spc, source, error.Message);
                    }
                }
            });
        }

        private static StringBuilder BeginSource(string ns)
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
            return sb;
        }

        /// <summary>
        /// The asset's FixedStep frames and the value types they hold, in a static class named after
        /// the asset so a frame keeps the name it has in a client build; null when no map forms a frame.
        /// </summary>
        private static string? BuildServerFrames(
            InputActionMapInfo asset, string ns, string typeName, bool hasPostcardCodec)
        {
            List<KeyValuePair<string, List<InputActionInfo>>> frameMaps = asset.Maps
                .Where(kvp => FixedStepBlocker(asset, SanitizeIdentifier(kvp.Key), kvp.Value) == null)
                .OrderBy(kvp => kvp.Key, System.StringComparer.Ordinal)
                .ToList();
            if (frameMaps.Count == 0) return null;

            var frameValueTypes = new HashSet<string>(
                frameMaps.SelectMany(kvp => kvp.Value).Select(action => action.ValueType),
                System.StringComparer.Ordinal);
            StringBuilder sb = BeginSource(ns);
            string assetName = GeneratorStrings.EscapeXml(asset.Name);
            sb.AppendLine($"    /// <summary>The FixedStep frames of {assetName}.</summary>");
            sb.AppendLine($"    public static class {typeName}");
            sb.AppendLine("    {");
            bool first = true;
            foreach (InputValueTypeInfo valueType in asset.ValueTypes
                .Where(t => !IsBuiltInValueType(t.Name) && frameValueTypes.Contains(t.Name))
                .OrderBy(t => t.Name, System.StringComparer.Ordinal))
            {
                if (!first) sb.AppendLine();
                EmitCustomValueStruct(sb, valueType);
                first = false;
            }
            foreach (var kvp in frameMaps)
            {
                EmitFixedStepFrame(sb, asset, SanitizeIdentifier(kvp.Key), kvp.Value, hasPostcardCodec);
            }
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildControls(InputActionMapInfo asset, string ns, string typeName, bool hasPostcardCodec)
        {
            StringBuilder sb = BeginSource(ns);
            sb.AppendLine($"    /// <summary>The actions of {GeneratorStrings.EscapeXml(asset.Name)} for one user. Take them with <see cref=\"For\"/>.</summary>");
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
                sb.AppendLine($"            public static InputActionMap {SanitizeIdentifier(kvp.Key)} {{ get; }} = CreateMap(0x{mapId:X16}UL, \"{GeneratorStrings.LiteralBody(kvp.Key)}\");");
            }
            sb.AppendLine("        }");

            foreach (var kvp in maps)
            {
                string mapName = SanitizeIdentifier(kvp.Key);
                string mapStruct = mapName.TrimStart('@') + "Actions";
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
                    sb.AppendLine($"                HandleAccess<{managedType}>.Create(_user, 0x{actionId:X16}UL, \"{GeneratorStrings.LiteralBody(path)}\", {descriptor});");
                }
                if (fixedStep)
                {
                    ulong mapId = XxHash64.Hash(Encoding.UTF8.GetBytes(mapKey));
                    EmitFixedStepEvent(sb, mapName, kvp.Key, mapId, mapKey, kvp.Value);
                }
                sb.AppendLine("        }");
                if (fixedStep)
                {
                    EmitFixedStepHandler(sb, mapName);
                    EmitFixedStepFrame(sb, asset, mapName, kvp.Value, hasPostcardCodec);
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
