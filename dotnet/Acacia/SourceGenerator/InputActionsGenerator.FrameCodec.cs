// A FixedStep frame as an RPC argument. Each frame writes and reads itself as
// postcard, member by member, so the receiver checks every bool and press
// count a client sends; its layout hash joins the signature of an RPC that
// takes it, so peers whose maps differ disagree. The networking generator
// cannot see the frames this generator emits, so it asks FrameTypes which
// frames the project has.

using System.Collections.Generic;
using System.Linq;
using System.Text;
using Acacia.Shared;

namespace Acacia.SourceGenerator
{
    public partial class InputActionsGenerator
    {
        private const string HiddenMember =
            "[global::System.ComponentModel.EditorBrowsable(global::System.ComponentModel.EditorBrowsableState.Never)]";

        /// <summary>The frames the input assets generate, named as the controls structs that hold them.</summary>
        internal static List<InputFrameType> FrameTypes(
            IEnumerable<InputActionMapInfo?> assets,
            string projectNamespace
        )
        {
            var frames = new List<InputFrameType>();
            foreach (InputActionMapInfo? asset in assets)
            {
                if (asset == null)
                {
                    continue;
                }

                string ns = asset.Namespace ?? projectNamespace;
                string controls = SanitizeIdentifier(asset.Name);
                foreach (var kvp in asset.Maps.OrderBy(k => k.Key, System.StringComparer.Ordinal))
                {
                    string mapName = SanitizeIdentifier(kvp.Key);
                    if (FixedStepBlocker(asset, mapName, kvp.Value) == null)
                    {
                        frames.Add(
                            new InputFrameType(
                                ns,
                                controls,
                                mapName.TrimStart('@') + "Frame",
                                FrameLayoutHash(asset, kvp.Value)
                            )
                        );
                    }
                }
            }
            return frames;
        }

        /// <summary>
        /// The hash of the frame's wire layout: the tick, then each action's name and wire type in frame order.
        /// </summary>
        private static ulong FrameLayoutHash(InputActionMapInfo asset, List<InputActionInfo> actions)
        {
            var layout = new StringBuilder("acacia.input.frame:tick:u32");
            foreach (InputActionInfo action in FrameOrder(actions))
            {
                layout.Append(';').Append(action.Name).Append(':');
                string? wire = ActionWire(action.ValueType);
                if (wire != null)
                {
                    layout.Append(wire);
                    continue;
                }

                InputValueTypeInfo custom = CustomValueType(asset, action.ValueType);
                layout
                    .Append('{')
                    .Append(string.Join(",", custom.Fields.Select(f => f.Name + ":" + FieldWire(f.Type))))
                    .Append('}');
            }
            return XxHash3.HashUtf8(layout.ToString());
        }

        /// <summary>The frame's WriteRpc and ReadRpc, which a generated RPC calls to send and receive it.</summary>
        private static void EmitFrameCodec(
            StringBuilder sb,
            InputActionMapInfo asset,
            string frame,
            List<InputActionInfo> ordered
        )
        {
            sb.AppendLine();
            sb.AppendLine(
                "            /// <summary>Writes the frame as an RPC argument: the tick, then each action in order.</"
                    + "summary>"
            );
            sb.AppendLine("            " + HiddenMember);
            sb.AppendLine(
                "            internal void WriteRpc(ref global::Acacia.Engine.Networking.PostcardWriter __writer)"
            );
            sb.AppendLine("            {");
            sb.AppendLine("                __writer.WriteU32(this.Tick);");
            foreach (InputActionInfo action in ordered)
            {
                foreach (string statement in WriteAction(asset, action, "this." + SanitizeIdentifier(action.Name)))
                {
                    sb.AppendLine("                " + statement);
                }
            }
            sb.AppendLine("            }");
            sb.AppendLine();
            sb.AppendLine("            /// <summary>Reads a frame that WriteRpc wrote.</summary>");
            sb.AppendLine("            " + HiddenMember);
            sb.AppendLine(
                $"            internal static {frame} ReadRpc(ref global::Acacia.Engine.Networking.PostcardReader "
                    + "__reader) =>"
            );
            string reads = string.Join("", ordered.Select(action => ", " + ReadAction(asset, action)));
            sb.AppendLine($"                new {frame}(__reader.ReadU32(){reads});");
        }

        private static IEnumerable<string> WriteAction(InputActionMapInfo asset, InputActionInfo action, string value)
        {
            string? wire = ActionWire(action.ValueType);
            if (wire != null)
            {
                return WriteWire(wire, value);
            }

            return CustomValueType(asset, action.ValueType)
                .Fields.SelectMany(f => WriteWire(FieldWire(f.Type), value + "." + SanitizeIdentifier(f.Name)));
        }

        private static string ReadAction(InputActionMapInfo asset, InputActionInfo action)
        {
            string? wire = ActionWire(action.ValueType);
            if (wire != null)
            {
                return ReadWire(wire);
            }

            InputValueTypeInfo custom = CustomValueType(asset, action.ValueType);
            string type = SanitizeIdentifier(custom.Name);
            return custom.Fields.Count == 0
                ? $"default({type})"
                : $"new {type}({string.Join(", ", custom.Fields.Select(f => ReadWire(FieldWire(f.Type))))})";
        }

        /// <summary>The value type FixedStepBlocker found declared for a frame member.</summary>
        private static InputValueTypeInfo CustomValueType(InputActionMapInfo asset, string valueType)
        {
            return asset.ValueTypes.First(t => t.Name == valueType);
        }

        /// <summary>A built-in value type's wire type, or null for a custom value type.</summary>
        private static string? ActionWire(string valueType)
        {
            switch (valueType)
            {
                case "Button":
                    return "button";
                case "Axis":
                    return "f32";
                case "Vector2":
                    return "vector2";
                case "Vector3":
                    return "vector3";
                case "Quaternion":
                    return "quaternion";
                case "Pose":
                    return "pose";
                default:
                    return null;
            }
        }

        /// <summary>
        /// A custom value type field's wire type; FixedStepBlocker rejects fields a frame cannot hold.
        /// </summary>
        private static string FieldWire(string fieldType)
        {
            switch (NormalizeFieldType(fieldType))
            {
                case "bool":
                    return "bool";
                case "int":
                    return "i32";
                case "Vector2":
                    return "vector2";
                case "Vector3":
                    return "vector3";
                case "Quaternion":
                    return "quaternion";
                case "InputPose":
                    return "pose";
                default:
                    return "f32";
            }
        }

        private static IEnumerable<string> WriteWire(string wire, string value)
        {
            switch (wire)
            {
                case "bool":
                    return new[] { $"__writer.WriteBool({value});" };
                case "i32":
                    return new[] { $"__writer.WriteI32({value});" };
                case "button":
                    return new[]
                    {
                        $"__writer.WriteBool({value}.IsPressed);",
                        $"__writer.WriteI32({value}.PressCount);",
                        $"__writer.WriteBool({value}.WasReleased);",
                    };
                case "vector2":
                    return WriteComponents(value, "X", "Y");
                case "vector3":
                    return WriteComponents(value, "X", "Y", "Z");
                case "quaternion":
                    return WriteComponents(value, "X", "Y", "Z", "W");
                case "pose":
                    return WriteWire("vector3", value + ".Position")
                        .Concat(WriteWire("quaternion", value + ".Rotation"));
                default:
                    return new[] { $"__writer.WriteF32({value});" };
            }
        }

        private static IEnumerable<string> WriteComponents(string value, params string[] components)
        {
            return components.Select(c => $"__writer.WriteF32({value}.{c});");
        }

        private static string ReadWire(string wire)
        {
            switch (wire)
            {
                case "bool":
                    return "__reader.ReadBool()";
                case "i32":
                    return "__reader.ReadI32()";
                case "button":
                    return "new global::Acacia.Engine.InputButtonState(__reader.ReadBool(), __reader.ReadI32(), "
                        + "__reader.ReadBool())";
                case "vector2":
                    return "new global::System.Numerics.Vector2(" + ReadComponents(2) + ")";
                case "vector3":
                    return "new global::System.Numerics.Vector3(" + ReadComponents(3) + ")";
                case "quaternion":
                    return "new global::System.Numerics.Quaternion(" + ReadComponents(4) + ")";
                case "pose":
                    return "new global::Acacia.Engine.InputPose("
                        + ReadWire("vector3")
                        + ", "
                        + ReadWire("quaternion")
                        + ")";
                default:
                    return "__reader.ReadF32()";
            }
        }

        private static string ReadComponents(int count)
        {
            return string.Join(", ", Enumerable.Repeat("__reader.ReadF32()", count));
        }
    }
}
