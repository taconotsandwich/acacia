using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator
    {
        /// <summary>
        /// The wire type of a parameter as the RPC signature names it. A
        /// struct is named by its fields' names and wire types in order, and
        /// an enum by its members' names and values, so peers that renamed,
        /// swapped or renumbered them disagree at the handshake rather than
        /// misread each other. The type's own name stays out: two peers
        /// agree when their layouts do. A struct that holds its own type names
        /// the repeat <c>back&lt;N&gt;</c>, where N counts the enclosing structs
        /// outward from 0 for the innermost.
        /// </summary>
        private static string RpcWireType(NetWireType type) => RpcWireType(type, new List<NetStructCodec>());

        /// <param name="type">The wire type to format.</param>
        /// <param name="enclosing">The structs whose fields enclose <paramref name="type"/>, outermost first.</param>
        private static string RpcWireType(NetWireType type, List<NetStructCodec> enclosing)
        {
            switch (type.Kind)
            {
                case NetFieldKind.Entity:
                    return "entityref";
                case NetFieldKind.Array:
                case NetFieldKind.List:
                    return "seq<" + RpcWireType(type.Element!, enclosing) + ">";
                case NetFieldKind.OptionValue:
                    return "option<" + RpcWireType(type.Element!, enclosing) + ">";
                case NetFieldKind.Struct:
                {
                    // A struct inside itself names the enclosing one it repeats,
                    // counted outward from 0, so the signature stays finite.
                    NetStructCodec codec = type.Struct!;
                    int index = enclosing.FindIndex(open => open.Name == codec.Name);
                    if (index >= 0)
                        return "back<"
                            + (enclosing.Count - 1 - index).ToString(System.Globalization.CultureInfo.InvariantCulture)
                            + ">";
                    enclosing.Add(codec);
                    string fields = string.Join(
                        ",",
                        codec.Fields.Select(field => field.Name + ":" + RpcWireType(field.Type, enclosing))
                    );
                    enclosing.RemoveAt(enclosing.Count - 1);
                    return "struct<" + fields + ">";
                }
                case NetFieldKind.Enum:
                    return (type.Enum!.IsFlags ? "flags<" : "enum<")
                        + string.Join(
                            ",",
                            type.Enum.Members.Select(member =>
                                member.Value
                                + "="
                                + member.Key.ToString(System.Globalization.CultureInfo.InvariantCulture)
                            )
                        )
                        + ">";
                case NetFieldKind.InputFrame:
                    return "frame<" + type.LayoutHash.ToString("x16") + ">";
                case NetFieldKind.NetSerializable:
                    // The generator cannot see a hand-written layout, so the type names it.
                    return "netserializable<" + type.CanonicalName + ">";
                default:
                    return type.Kind.ToString().ToLowerInvariant();
            }
        }

        private static void EmitRpcRegistration(StringBuilder sb, List<NetworkScriptInfo> scripts)
        {
            sb.AppendLine("        internal static void RegisterRpcMethods()");
            sb.AppendLine("        {");
            foreach (NetworkScriptInfo script in scripts.Where(s => s.NetworkTypeId.HasValue && s.InheritsAcaciaScript))
                sb.AppendLine(
                    "            global::Acacia.Engine.CompilerServices.ScriptRuntime."
                        + $"RegisterNetworkContract<{script.CodeQualifiedName}>(0x{script.NetworkTypeId!.Value:X16}UL);"
                );
            foreach (NetworkScriptInfo script in scripts.Where(s => s.RpcMethods.Count != 0))
            {
                sb.AppendLine(
                    "            global::Acacia.Engine.CompilerServices.ScriptRuntime."
                        + $"RegisterRpcMethods<{script.CodeQualifiedName}>("
                );
                sb.AppendLine("                new global::Acacia.Engine.Networking.ScriptRpcMethod[] {");
                foreach (RpcMethodInfo method in script.RpcMethods)
                {
                    bool server = method.Direction == RpcDirection.ServerRpc;
                    sb.AppendLine(
                        $"                    new(0x{method.DispatchId:X16}UL, 0x{method.Signature:X16}UL, "
                            + $"{(server ? "true" : "false")}, {(method.RequireOwner ? "true" : "false")}, "
                            + $"{(method.Predict ? "true" : "false")}),"
                    );
                }
                sb.AppendLine("                });");
            }
            sb.AppendLine("        }");
        }

        private static void EmitScriptRpcBindings(StringBuilder sb, List<NetworkScriptInfo> scripts)
        {
            foreach (NetworkScriptInfo script in scripts.Where(s => s.RpcMethods.Count != 0))
            {
                if (script.Namespace.Length != 0)
                    sb.AppendLine("namespace " + script.Namespace + " {");
                sb.AppendLine(
                    $"partial class @{script.ClassName} : "
                        + "global::Acacia.Engine.CompilerServices.IGeneratedScriptMethods"
                );
                sb.AppendLine("{");
                sb.AppendLine(
                    "    void global::Acacia.Engine.CompilerServices.IGeneratedScriptMethods.InvokeScriptMethod("
                        + "ulong methodId, global::System.ReadOnlySpan<byte> arguments)"
                );
                sb.AppendLine("    {");
                sb.AppendLine(
                    "        global::Acacia.Engine.Networking.RpcContext __context = "
                        + "global::Acacia.Engine.CompilerServices.ScriptRpcContext.Read(ref arguments, this);"
                );
                sb.AppendLine(
                    "        var __reader = new global::Acacia.Engine.CompilerServices.PostcardReader(arguments);"
                );
                sb.AppendLine("        switch (methodId)");
                sb.AppendLine("        {");
                foreach (RpcMethodInfo method in script.RpcMethods)
                {
                    sb.AppendLine($"            case 0x{method.DispatchId:X16}UL:");
                    sb.AppendLine("            {");
                    for (int index = 0; index < method.Parameters.Count; index++)
                    {
                        RpcParameterInfo parameter = method.Parameters[index];
                        string local = "__arg" + index;
                        sb.AppendLine($"                {parameter.CodeType} {local} = default!;");
                        sb.AppendLine(
                            "                " + EmitDecodeStatement("__reader", local, parameter.Classification!)
                        );
                    }
                    sb.AppendLine(
                        "                if (__reader.Remaining != 0) throw new global::System."
                            + "InvalidOperationException(\"RPC payload has trailing bytes.\");"
                    );
                    var args = method.Parameters.Select((_, index) => "__arg" + index).ToList();
                    if (method.HasContext)
                        args.Insert(0, "__context");
                    sb.AppendLine($"                this.@{method.MethodName}({string.Join(", ", args)});");
                    sb.AppendLine("                return;");
                    sb.AppendLine("            }");
                }
                sb.AppendLine(
                    "            default: throw new global::System.InvalidOperationException(\"Unknown script RPC "
                        + "method.\");"
                );
                sb.AppendLine("        }");
                sb.AppendLine("    }");

                foreach (RpcMethodInfo method in script.RpcMethods)
                {
                    bool server = method.Direction == RpcDirection.ServerRpc;
                    var parameters = method.Parameters.Select(p => p.CodeType + " @" + p.Name).ToList();
                    if (!server)
                        parameters.Add("global::Acacia.Engine.Networking.ConnectionId __recipient = default");
                    sb.AppendLine($"    public void Send{method.MethodName}({string.Join(", ", parameters)})");
                    sb.AppendLine("    {");
                    sb.AppendLine(
                        "        var __writer = new global::Acacia.Engine.CompilerServices.PostcardWriter(64);"
                    );
                    foreach (RpcParameterInfo parameter in method.Parameters)
                        sb.AppendLine(
                            "        "
                                + EmitEncodeStatement(
                                    "__writer",
                                    "@" + parameter.Name,
                                    parameter.Classification!,
                                    parameter.Name
                                )
                        );
                    string target =
                        server ? "null"
                        : method.RpcTargetExpression == null ? "global::Acacia.Engine.Networking.RpcTarget.All"
                        : "global::" + method.RpcTargetExpression;
                    sb.AppendLine(
                        "        global::Acacia.Engine.CompilerServices.ScriptRpcSender.Send(this, "
                            + $"0x{method.DispatchId:X16}UL, {target}, {(server ? "default" : "__recipient")}, "
                            + "__writer.ToArray());"
                    );
                    sb.AppendLine("    }");
                }
                sb.AppendLine("}");
                if (script.Namespace.Length != 0)
                    sb.AppendLine("}");
            }
        }
    }
}
