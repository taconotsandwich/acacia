using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class InputActionsGenerator
    {
        /// <summary>The <c>type</c> value of an input map asset's <c>.acaciadata</c> document.</summary>
        internal const string ActionMapType = "acacia.input.inputactionmap";

        /// <summary>The <c>type</c> value of a device layout's <c>.acaciadata</c> document.</summary>
        internal const string DeviceLayoutType = "acacia.input.inputdevicelayout";

        private static readonly DiagnosticDescriptor InvalidInputAsset = new DiagnosticDescriptor(
            "ACACIA802",
            "Invalid input asset",
            "{0}",
            "Acacia.Input",
            DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        internal static bool IsLayoutFile(string path)
        {
            string normalized = path.Replace('\\', '/');
            return normalized.EndsWith(".acaciadata", StringComparison.OrdinalIgnoreCase)
                && (
                    normalized.StartsWith("layouts/", StringComparison.OrdinalIgnoreCase)
                    || normalized.IndexOf("/layouts/", StringComparison.OrdinalIgnoreCase) >= 0
                );
        }

        internal static InputSource ReadInputSource(string path, string source)
        {
            try
            {
                TomlTable root = GeneratorToml.Parse(source);
                string? type = root.String("type");
                return new InputSource(
                    path,
                    source,
                    IsInputSettings(path) || type == ActionMapType || type == DeviceLayoutType ? root : null,
                    null
                );
            }
            catch (FormatException error)
            {
                bool relevant =
                    IsInputSettings(path)
                    || source.IndexOf(ActionMapType, StringComparison.Ordinal) >= 0
                    || source.IndexOf(DeviceLayoutType, StringComparison.Ordinal) >= 0;
                return new InputSource(path, source, null, relevant ? error.Message : null);
            }
        }

        internal static void ReportInputError(SourceProductionContext context, InputSource source, string message)
        {
            var text = SourceText.From(source.Text);
            var span = new TextSpan(0, 0);
            context.ReportDiagnostic(
                Diagnostic.Create(
                    InvalidInputAsset,
                    Location.Create(source.Path, span, text.Lines.GetLinePositionSpan(span)),
                    message
                )
            );
        }

        internal static InputActionMapInfo? ParseInputActionMap(string path, string toml)
        {
            InputSource source = ReadInputSource(path, toml);
            if (source.Root == null)
                return null;
            try
            {
                return ParseInputActionMap(path, source.Root);
            }
            catch (FormatException)
            {
                return null;
            }
        }

        private static InputActionMapInfo? ParseInputActionMap(string path, TomlTable root)
        {
            if (root.String("type") != ActionMapType)
                return null;
            var maps = new Dictionary<string, List<InputActionInfo>>(StringComparer.Ordinal);
            var mapKeys = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var mapEntry in root.Table("maps"))
            {
                TomlTable map = RequireTable(mapEntry.Value, mapEntry.Key);
                string? key = map.String("id");
                if (key != null)
                    mapKeys.Add(mapEntry.Key, key);
                var actions = new List<InputActionInfo>();
                foreach (var entry in map.Table("actions"))
                {
                    TomlTable action = RequireTable(entry.Value, entry.Key);
                    string type = RequiredString(action, "type");
                    actions.Add(
                        new InputActionInfo(entry.Key, type, action.String("value") ?? type, action.String("id"))
                    );
                }
                maps.Add(mapEntry.Key, actions);
            }
            var values = new List<InputValueTypeInfo>();
            foreach (var entry in root.Table("valueTypes"))
            {
                var value = new InputValueTypeInfo(entry.Key);
                foreach (object field in RequireTable(entry.Value, entry.Key).Array("fields"))
                {
                    TomlTable table = RequireTable(field, "field");
                    value.AddField(
                        new InputValueFieldInfo(RequiredString(table, "name"), RequiredString(table, "type"))
                    );
                }
                values.Add(value);
            }
            if (maps.Count == 0)
                return null;
            string? ns = root.String("namespace");
            return new InputActionMapInfo(
                path,
                System.IO.Path.GetFileNameWithoutExtension(path),
                ns == null ? null : GeneratorNaming.SanitizeNamespace(ns),
                maps,
                mapKeys,
                values
            );
        }

        private static TomlTable RequireTable(object value, string name) =>
            value as TomlTable ?? throw new FormatException($"'{name}' must be a table");

        private static string RequiredString(TomlTable table, string key) =>
            table.String(key) ?? throw new FormatException($"missing '{key}'");

        private sealed class InputCatalog
        {
            internal readonly HashSet<string> Paths = new HashSet<string>(StringComparer.Ordinal);
            internal readonly HashSet<string> Usages = new HashSet<string>(StringComparer.Ordinal);
            internal readonly HashSet<string> Schemes = new HashSet<string>(StringComparer.Ordinal);
            internal readonly HashSet<string> Actions = new HashSet<string>(StringComparer.Ordinal);

            internal void Add(InputSource source)
            {
                if (source.Root == null)
                    return;
                if (IsInputSettings(source.Path))
                {
                    foreach (string scheme in source.Root.Table("input").Table("schemes").Keys)
                        Schemes.Add(scheme);
                }
                if (source.Root.String("type") != DeviceLayoutType)
                    return;
                string name = RequiredString(source.Root, "name");
                foreach (object value in source.Root.Array("controls"))
                {
                    TomlTable control = RequireTable(value, "control");
                    Paths.Add(name + "/" + RequiredString(control, "name"));
                    foreach (object usage in control.Array("usages"))
                    {
                        if (usage is not string role)
                            throw new FormatException("usage must be a string");
                        Usages.Add(role);
                    }
                }
            }
        }

        private static void ValidateInputAsset(InputActionMapInfo asset, TomlTable root, InputCatalog catalog)
        {
            foreach (InputValueTypeInfo value in asset.ValueTypes)
            foreach (InputValueFieldInfo field in value.Fields)
                if (FieldTypeToManagedType(field.Type) == "InputValue")
                    throw new FormatException(
                        $"unknown value-field type '{field.Type}' in '{value.Name}.{field.Name}'"
                    );

            var actionKeys = new HashSet<string>(StringComparer.Ordinal);
            var namedActions = new List<string>();
            foreach (var map in asset.Maps)
            {
                string mapKey = asset.MapKeys.TryGetValue(map.Key, out string? key) ? key : map.Key;
                foreach (InputActionInfo action in map.Value)
                {
                    string actionKey = action.Key ?? mapKey + "/" + action.Name;
                    if (!actionKeys.Add(actionKey) || catalog.Actions.Contains(actionKey))
                        throw new FormatException($"duplicate action key '{actionKey}'");
                    if (
                        action.ActionType != "Button"
                        && action.ActionType != "Axis"
                        && action.ActionType != "Vector2"
                        && action.ActionType != "PassThrough"
                    )
                        throw new FormatException($"unknown action type '{action.ActionType}'");
                    if (!IsBuiltInValueType(action.ValueType) && !asset.ValueTypes.Any(v => v.Name == action.ValueType))
                        throw new FormatException($"unknown value type '{action.ValueType}'");
                    TomlTable definition = root.Table("maps").Table(map.Key).Table("actions").Table(action.Name);
                    var bindingIds = new HashSet<(string Scheme, string Id)>();
                    foreach (object value in definition.Array("bindings"))
                        ValidateBinding(RequireTable(value, "binding"), catalog, bindingIds, namedActions);
                }
            }
            foreach (string named in namedActions)
                if (!actionKeys.Contains(named))
                    throw new FormatException($"interaction names undeclared action '{named}'");
            catalog.Actions.UnionWith(actionKeys);
        }

        private static void ValidateBinding(
            TomlTable binding,
            InputCatalog catalog,
            HashSet<(string Scheme, string Id)> ids,
            List<string> namedActions
        )
        {
            string? path = binding.String("path");
            string? usage = binding.String("usage");
            string? composite = binding.String("composite");
            int sources = (path == null ? 0 : 1) + (usage == null ? 0 : 1) + (composite == null ? 0 : 1);
            if (sources > 1)
                throw new FormatException("binding has more than one of path, usage and composite");
            if (sources == 0)
                throw new FormatException("binding has none of path, usage and composite");
            string scheme = binding.String("scheme") ?? "";
            if (scheme.Length > 0 && !catalog.Schemes.Contains(scheme))
                throw new FormatException($"undeclared control scheme '{scheme}'");
            string? id = binding.String("id");
            if (id != null)
            {
                if (
                    id.Length == 0
                    || !(id[0] >= 'a' && id[0] <= 'z' || id[0] >= 'A' && id[0] <= 'Z')
                    || id.IndexOfAny(new[] { '@', '#', '.' }) >= 0
                )
                    throw new FormatException($"binding id '{id}' must start with a letter and contain no @, # or .");
                if (!ids.Add((scheme, id)))
                    throw new FormatException($"duplicate binding id '{id}' in scheme '{scheme}'");
            }
            if (path != null)
                ValidatePath(path, catalog);
            if (usage != null && !catalog.Usages.Contains(usage))
                throw new FormatException($"unknown control usage '{usage}'");
            if (composite != null)
            {
                string[] parts = composite switch
                {
                    "Directions" => new[] { "up", "down", "left", "right" },
                    "TwoKey" => new[] { "negative", "positive" },
                    "OneModifier" => new[] { "modifier", "binding" },
                    "TwoModifier" => new[] { "modifier1", "modifier2", "binding" },
                    _ => throw new FormatException($"unknown composite '{composite}'"),
                };
                TomlTable declared = binding.Table("parts");
                foreach (string part in parts)
                    ValidatePath(RequiredString(declared, part), catalog);
            }
            foreach (object processor in binding.Array("processors"))
            {
                if (processor is not string name)
                    throw new FormatException("processor must be a string");
                ValidateOperation(name, true);
            }
            string? interaction = binding.String("interaction");
            if (interaction != null)
            {
                ValidateOperation(interaction, false);
                namedActions.AddRange(InteractionActions(interaction));
            }
        }

        /// <summary>
        /// The identity keys of the actions an interaction names: a Chorded chord, or a Combo's
        /// steps after its window.
        /// </summary>
        private static IEnumerable<string> InteractionActions(string interaction)
        {
            int open = interaction.IndexOf('(');
            int close = interaction.LastIndexOf(')');
            if (open < 0 || close < open)
                return Array.Empty<string>();
            string name = interaction.Substring(0, open).Trim();
            string[] arguments = interaction.Substring(open + 1, close - open - 1).Split(',');
            return name switch
            {
                "Chorded" => new[] { arguments[0].Trim() },
                "Combo" => arguments.Skip(1).Select(step => step.Trim()),
                _ => Array.Empty<string>(),
            };
        }

        private static void ValidatePath(string path, InputCatalog catalog)
        {
            if (!catalog.Paths.Contains(path))
                throw new FormatException($"unknown control path '{path}'");
        }

        private static void ValidateOperation(string operation, bool processor)
        {
            int paren = operation.IndexOf('(');
            string name = (paren < 0 ? operation : operation.Substring(0, paren)).Trim();
            string[] names = processor
                ? new[]
                {
                    "Deadzone",
                    "Scale",
                    "ScaleByDeltaTime",
                    "Clamp",
                    "Threshold",
                    "Curve",
                    "StickDeadzone",
                    "Normalize",
                    "Invert",
                    "InvertVector2",
                    "ScaleVector2",
                }
                : new[] { "Hold", "Tap", "SlowTap", "MultiTap", "Press", "Threshold", "Chorded", "Combo", "Pulse" };
            if (!names.Contains(name, StringComparer.Ordinal))
                throw new FormatException($"unknown {(processor ? "processor" : "interaction")} '{operation}'");
        }
    }
}
