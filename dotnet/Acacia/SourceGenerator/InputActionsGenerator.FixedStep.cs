// The per-map FixedStep event: a frame struct per map, holding the fixed
// step's tick and every action over the step, its handler delegate, and the
// event on the map's actions struct. A frame is blittable and can travel as
// an RPC argument when Networking is available (.FrameCodec.cs). A map whose
// actions cannot all live in one frame gets no event.

using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class InputActionsGenerator
    {
        private static readonly DiagnosticDescriptor NoFixedStepEvent = new DiagnosticDescriptor(
            "ACACIA801",
            "Input map has no FixedStep event",
            "Input map '{0}' in '{1}' has no FixedStep event: {2}",
            "Acacia.Input",
            DiagnosticSeverity.Info,
            isEnabledByDefault: true
        );

        private static void ReportFixedStepDiagnostics(SourceProductionContext context, InputActionMapInfo asset)
        {
            foreach (var kvp in asset.Maps.OrderBy(k => k.Key, System.StringComparer.Ordinal))
            {
                string? reason = FixedStepBlocker(asset, SanitizeIdentifier(kvp.Key), kvp.Value);
                if (reason != null)
                {
                    context.ReportDiagnostic(
                        Diagnostic.Create(NoFixedStepEvent, Location.None, kvp.Key, asset.Path, reason)
                    );
                }
            }
        }

        /// <summary>Why the map's actions cannot form a frame, or null when they can.</summary>
        private static string? FixedStepBlocker(InputActionMapInfo asset, string mapName, List<InputActionInfo> actions)
        {
            // The generated members an action's property or frame member would collide with.
            var reserved = new HashSet<string>(System.StringComparer.Ordinal)
            {
                "Tick",
                "FixedStep",
                "_fixedStepInvoker",
                mapName.TrimStart('@') + "Frame",
                "WriteRpc",
                "ReadRpc",
            };
            var parameters = new HashSet<string>(System.StringComparer.Ordinal) { "tick" };
            foreach (InputActionInfo action in FrameOrder(actions))
            {
                if (reserved.Contains(SanitizeIdentifier(action.Name)))
                {
                    return $"action '{action.Name}' has the name of a generated FixedStep member";
                }

                if (!parameters.Add(ToParameterName(action.Name)))
                {
                    return $"action '{action.Name}' would share the frame constructor parameter "
                        + $"'{ToParameterName(action.Name)}'";
                }

                switch (action.ValueType)
                {
                    case "None":
                    case "PassThrough":
                    case "InputValue":
                        return $"action '{action.Name}' has the untyped value '{action.ValueType}'";
                }

                if (IsBuiltInValueType(action.ValueType))
                {
                    continue;
                }

                InputValueTypeInfo? custom = asset.ValueTypes.FirstOrDefault(t => t.Name == action.ValueType);
                if (custom == null)
                {
                    return $"action '{action.Name}' has the undeclared value type '{action.ValueType}'";
                }

                InputValueFieldInfo? field = custom.Fields.FirstOrDefault(f =>
                    FieldTypeToManagedType(f.Type) == "InputValue"
                );
                if (field != null)
                {
                    return $"field '{field.Name}' of value type '{custom.Name}' has the type '{field.Type}', which a "
                        + "frame cannot hold";
                }
            }

            return null;
        }

        /// <summary>
        /// The order of a frame's members, of its constructor's parameters and of its wire layout: by name.
        /// </summary>
        private static List<InputActionInfo> FrameOrder(List<InputActionInfo> actions)
        {
            return actions.OrderBy(a => a.Name, System.StringComparer.Ordinal).ToList();
        }

        private static string FrameMemberType(InputActionInfo action)
        {
            return action.ValueType == "Button" ? "InputButtonState" : ValueTypeToManagedType(action.ValueType);
        }

        /// <summary>The handler delegate of the map's FixedStep event, nested in the controls struct.</summary>
        private static void EmitFixedStepHandler(StringBuilder sb, string mapName)
        {
            string frame = mapName.TrimStart('@') + "Frame";
            sb.AppendLine();
            sb.AppendLine(
                $"        /// <summary>Handles one fixed step of the {GeneratorStrings.EscapeXml(mapName)} map.</"
                    + "summary>"
            );
            sb.AppendLine($"        public delegate void {frame}Handler(in {frame} frame);");
        }

        /// <summary>The frame struct, nested in the type named after the asset.</summary>
        private static void EmitFixedStepFrame(
            StringBuilder sb,
            InputActionMapInfo asset,
            string mapName,
            List<InputActionInfo> actions,
            bool hasPostcardCodec
        )
        {
            List<InputActionInfo> ordered = FrameOrder(actions);
            string frame = mapName.TrimStart('@') + "Frame";
            sb.AppendLine();
            sb.AppendLine(
                $"        /// <summary>One fixed step of the {GeneratorStrings.EscapeXml(mapName)} map for one user: "
                    + "the step's tick, then each action over the step.</summary>"
            );
            sb.AppendLine(
                "        [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind."
                    + "Sequential)]"
            );
            sb.AppendLine($"        public readonly struct {frame}");
            sb.AppendLine("        {");
            // Verbatim, so an action named like a keyword still makes a parameter.
            string parameters = string.Join(
                "",
                ordered.Select(a => ", " + FrameMemberType(a) + " @" + ToParameterName(a.Name))
            );
            sb.AppendLine($"            public {frame}(uint tick{parameters})");
            sb.AppendLine("            {");
            sb.AppendLine("                Tick = tick;");
            foreach (InputActionInfo action in ordered)
            {
                sb.AppendLine($"                {SanitizeIdentifier(action.Name)} = @{ToParameterName(action.Name)};");
            }
            sb.AppendLine("            }");
            sb.AppendLine();
            sb.AppendLine(
                "            /// <summary>The fixed step's tick: Time.FixedTickCount as the 32-bit input sequence.</"
                    + "summary>"
            );
            sb.AppendLine("            public uint Tick { get; }");
            foreach (InputActionInfo action in ordered)
            {
                sb.AppendLine(
                    $"            public {FrameMemberType(action)} {SanitizeIdentifier(action.Name)} {{ get; }}"
                );
            }
            if (hasPostcardCodec)
                EmitFrameCodec(sb, asset, frame, ordered);
            sb.AppendLine("        }");
        }

        /// <summary>The FixedStep event on the map's actions struct, and the invoker that builds its frames.</summary>
        private static void EmitFixedStepEvent(
            StringBuilder sb,
            string mapName,
            string mapDisplayName,
            ulong mapId,
            string mapKey,
            List<InputActionInfo> actions
        )
        {
            string frame = mapName.TrimStart('@') + "Frame";
            IEnumerable<string> reads = FrameOrder(actions)
                .Select(action =>
                {
                    string actionKey = action.Key ?? mapKey + "/" + action.Name;
                    ulong actionId = XxHash64.Hash(Encoding.UTF8.GetBytes(actionKey));
                    return action.ValueType == "Button"
                        ? $"samples.Button(0x{actionId:X16}UL)"
                        : $"samples.Read(0x{actionId:X16}UL, {ValueTypeToDescriptor(action.ValueType)})";
                });
            string arguments = string.Join("", reads.Select(r => ", " + r));
            sb.AppendLine();
            sb.AppendLine(
                "            /// <summary>Once per fixed step, before IFixedUpdate, with everything since this "
                    + "handler's last step.</summary>"
            );
            const string services = "global::Acacia.Engine.CompilerServices.";
            sb.AppendLine($"            public event {frame}Handler FixedStep");
            sb.AppendLine("            {");
            sb.AppendLine(
                $"                add => {services}InputFixedStep.Add(_user, 0x{mapId:X16}UL, \""
                    + $"{GeneratorStrings.LiteralBody(mapDisplayName)}\", value, _fixedStepInvoker);"
            );
            sb.AppendLine($"                remove => {services}InputFixedStep.Remove(_user, 0x{mapId:X16}UL, value);");
            sb.AppendLine("            }");
            sb.AppendLine();
            sb.AppendLine(
                $"            private static readonly {services}InputStepInvoker<{frame}Handler> _fixedStepInvoker ="
            );
            sb.AppendLine($"                static ({frame}Handler handler, in {services}InputStepSamples samples) =>");
            sb.AppendLine($"                    handler(new {frame}(samples.Tick{arguments}));");
        }
    }
}
