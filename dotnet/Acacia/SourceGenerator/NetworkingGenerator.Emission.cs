// Roslyn incremental source generator that discovers the user's networking
// surface and emits NetworkRegistration.g.cs:
//
//   - [NetMessage], [ServerRpc(derive)], [ClientRpc(derive)] structs:
//     generate a {Type}_Net helper with MessageTypeId (xxh3-64 of the path,
//     matching the Rust derive in acacia-net-derive) plus Encode/Decode
//     methods that produce/consume postcard-compatible bytes.
//
//   - [ServerRpc] / [ClientRpc] method attributes on AcaciaScript-derived
//     classes: emit a per-method dispatch helper that calls the FFI
//     raw-bytes pathway (acacia_net_rpc_send for typed routing or
//     acacia_net_send_bytes for point-to-point + acacia_net_broadcast_bytes
//     for fan-out).
//
//   - [ServerOnly] / [ClientOnly] class-level attributes: record so the
//     sibling Network-static-API + Engine ScriptRuntime can mask callback
//     dispatch on the wrong side.
//
//   - [Server] / [Client] method-level attributes: recorded as side-tagged
//     metadata; the sibling Network-static-API exposes the runtime helpers
//     that consult NetworkRegistration.SideForMethod(...) at the call site.
//
// MessageTypeId computation: xxh3_64 of "{Namespace}::{TypeName}" -- this
// matches the convention documented in crates/acacia-net/src/ffi.rs
// (the "Convention for C# types" subsection of the MessageTypeId section)
// and what core/message.rs:MessageTypeId::from_path produces for the Rust
// derive when its module_path!() matches.

using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator     {

        private static void EmitRegistrationTables(
            StringBuilder sb, List<NetMessageInfo> messages, List<NetworkScriptInfo> scripts)
        {
            sb.AppendLine("        public readonly struct MessageEntry");
            sb.AppendLine("        {");
            sb.AppendLine("            public readonly ulong TypeId;");
            sb.AppendLine("            public readonly string PathName;");
            sb.AppendLine("            public readonly string TypeFullName;");
            sb.AppendLine("            public readonly byte DefaultChannel;");
            sb.AppendLine("            public readonly byte MessageKind; // 0=NetMessage, 1=ServerRpc, 2=ClientRpc");
            sb.AppendLine("            public MessageEntry(ulong typeId, string pathName, string typeFullName, byte channel, byte kind)");
            sb.AppendLine("            { TypeId = typeId; PathName = pathName; TypeFullName = typeFullName; DefaultChannel = channel; MessageKind = kind; }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public readonly struct RpcEntry");
            sb.AppendLine("        {");
            sb.AppendLine("            public readonly ulong DispatchId;");
            sb.AppendLine("            public readonly string ScriptFullName;");
            sb.AppendLine("            public readonly string MethodName;");
            sb.AppendLine("            public readonly byte Direction; // 0=Server (client->server), 1=Client (server->client)");
            sb.AppendLine("            public readonly byte DefaultTarget; // RpcTarget discriminant (255 = unspecified)");
            sb.AppendLine("            public RpcEntry(ulong id, string script, string method, byte direction, byte target)");
            sb.AppendLine("            { DispatchId = id; ScriptFullName = script; MethodName = method; Direction = direction; DefaultTarget = target; }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public readonly struct SideRestriction");
            sb.AppendLine("        {");
            sb.AppendLine("            public readonly string ScriptFullName;");
            sb.AppendLine("            public readonly byte Side; // 0=Server, 1=Client");
            sb.AppendLine("            public SideRestriction(string s, byte side) { ScriptFullName = s; Side = side; }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public readonly struct SideMethodEntry");
            sb.AppendLine("        {");
            sb.AppendLine("            public readonly string ScriptFullName;");
            sb.AppendLine("            public readonly string MethodName;");
            sb.AppendLine("            public readonly byte Side; // 0=Server, 1=Client");
            sb.AppendLine("            public SideMethodEntry(string s, string m, byte side) { ScriptFullName = s; MethodName = m; Side = side; }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        public static readonly MessageEntry[] Messages = new MessageEntry[]");
            sb.AppendLine("        {");
            foreach (NetMessageInfo m in messages)
            {
                byte channel = m.DefaultChannel;
                byte kind = m.Kind switch
                {
                    NetMessageKind.Message => (byte)0,
                    NetMessageKind.ServerRpcType => (byte)1,
                    NetMessageKind.ClientRpcType => (byte)2,
                    _ => (byte)0,
                };
                sb.AppendLine($"            new MessageEntry(0x{m.MessageTypeId:X16}UL, \"{Escape(m.PathName)}\", \"{Escape(m.FullyQualifiedName)}\", {channel}, {kind}),");
            }
            sb.AppendLine("        };");
            sb.AppendLine();
            sb.AppendLine("        public static readonly RpcEntry[] Rpcs = new RpcEntry[]");
            sb.AppendLine("        {");
            foreach (NetworkScriptInfo s in scripts)
            {
                foreach (RpcMethodInfo r in s.RpcMethods)
                {
                    byte direction = r.Direction == RpcDirection.ServerRpc ? (byte)0 : (byte)1;
                    byte target = 255;
                    if (r.RpcTargetExpression != null)
                    {
                        // The expression is "Namespace.RpcTarget.All" etc; we extract the trailing
                        // identifier to choose a discriminant for the table -- without a stable enum
                        // contract we conservatively emit 255 and let the static-API agent resolve.
                        string trail = r.RpcTargetExpression;
                        int dot = trail.LastIndexOf('.');
                        string suffix = dot >= 0 ? trail.Substring(dot + 1) : trail;
                        target = suffix switch
                        {
                            "All" => (byte)0,
                            "Owner" => (byte)1,
                            "Others" => (byte)2,
                            "Single" => (byte)3,
                            _ => (byte)255,
                        };
                    }
                    sb.AppendLine($"            new RpcEntry(0x{r.DispatchId:X16}UL, \"{Escape(s.FullyQualifiedName)}\", \"{Escape(r.MethodName)}\", {direction}, {target}),");
                }
            }
            sb.AppendLine("        };");
            sb.AppendLine();
            sb.AppendLine("        public static readonly SideRestriction[] SideRestrictions = new SideRestriction[]");
            sb.AppendLine("        {");
            foreach (NetworkScriptInfo s in scripts)
            {
                if (s.SideRestriction == null) continue;
                byte side = s.SideRestriction == NetworkSide.Server ? (byte)0 : (byte)1;
                sb.AppendLine($"            new SideRestriction(\"{Escape(s.FullyQualifiedName)}\", {side}),");
            }
            sb.AppendLine("        };");
            sb.AppendLine();
            sb.AppendLine("        public static readonly SideMethodEntry[] SideMethods = new SideMethodEntry[]");
            sb.AppendLine("        {");
            foreach (NetworkScriptInfo s in scripts)
            {
                foreach (SideMethodInfo m in s.SideMethods)
                {
                    byte side = m.Side == NetworkSide.Server ? (byte)0 : (byte)1;
                    sb.AppendLine($"            new SideMethodEntry(\"{Escape(s.FullyQualifiedName)}\", \"{Escape(m.MethodName)}\", {side}),");
                }
            }
            sb.AppendLine("        };");
            sb.AppendLine();
        }

        private static void EmitRegisterAll(
            StringBuilder sb, List<NetMessageInfo> messages, List<NetworkScriptInfo> scripts)
        {
            sb.AppendLine("        /// <summary>");
            sb.AppendLine("        /// Idempotent registration entry-point. Called automatically from");
            sb.AppendLine("        /// a module initializer; safe to call manually from a custom bootstrap.");
            sb.AppendLine("        /// </summary>");
            sb.AppendLine("        public static void RegisterAll()");
            sb.AppendLine("        {");
            sb.AppendLine("            if (System.Threading.Interlocked.Exchange(ref _registered, 1) != 0)");
            sb.AppendLine("                return;");
            sb.AppendLine();
            sb.AppendLine("            // W8.5 fix A1: wire each [NetMessage] type into the managed");
            sb.AppendLine("            // NetTypeRegistry so Network.Send<T>/OnMessage<T> can resolve the");
            sb.AppendLine("            // codec. The previous build only registered the (typeId, channel)");
            sb.AppendLine("            // tuple with the FFI side and never told the managed layer about");
            sb.AppendLine("            // the encode/decode delegates, so every user-defined Send<T> threw.");
            foreach (NetMessageInfo m in messages)
            {
                if (m.Kind != NetMessageKind.Message)
                {
                    // RPC marker structs are wired through Rpc_*_* dispatchers
                    // instead of NetTypeRegistry.
                    continue;
                }
                string helperName = m.SimpleName + "_Net";
                sb.AppendLine($"            global::Acacia.Engine.Networking.NetTypeRegistry.Register<{m.CodeQualifiedName}>(");
                sb.AppendLine($"                global::Acacia.Engine.Generated.{helperName}.MessageTypeId,");
                sb.AppendLine($"                (global::Acacia.Engine.Networking.ChannelKind){m.DefaultChannel},");
                sb.AppendLine($"                static (in {m.CodeQualifiedName} value, global::System.Span<byte> destination) =>");
                sb.AppendLine($"                {{");
                sb.AppendLine($"                    byte[] bytes = global::Acacia.Engine.Generated.{helperName}.Encode(in value);");
                sb.AppendLine($"                    bytes.AsSpan().CopyTo(destination);");
                sb.AppendLine($"                    return bytes.Length;");
                sb.AppendLine($"                }},");
                sb.AppendLine($"                static (global::System.ReadOnlySpan<byte> payload, out {m.CodeQualifiedName} value) =>");
                sb.AppendLine($"                {{");
                sb.AppendLine($"                    value = global::Acacia.Engine.Generated.{helperName}.Decode(payload);");
                sb.AppendLine($"                    return true;");
                sb.AppendLine($"                }},");
                sb.AppendLine($"                encodeBufferHint: 1024);");
            }
            sb.AppendLine();
            sb.AppendLine("            // Transport registration is session-owned. NetSession registers");
            sb.AppendLine("            // send and receive type ids against whichever explicit backend");
            sb.AppendLine("            // is active when Network.Send<T> or Network.OnMessage<T> runs.");
            sb.AppendLine("        }");
        }

        private static void EmitSendHelpers(StringBuilder sb, List<NetMessageInfo> messages)
        {
            sb.AppendLine("        // -------- typed send helpers (one per [NetMessage] / RPC type) --------");
            foreach (NetMessageInfo m in messages)
            {
                string helperName = m.SimpleName + "_Net";
                sb.AppendLine($"        /// <summary>");
                sb.AppendLine($"        /// Encode + transmit <see cref=\"{m.FullyQualifiedName}\"/> via the raw-bytes FFI path.");
                sb.AppendLine($"        /// </summary>");
                sb.AppendLine($"        internal static uint Send(ulong connection, in {m.CodeQualifiedName} message, byte channel = {m.DefaultChannel})");
                sb.AppendLine("        {");
                sb.AppendLine($"            byte[] bytes = global::Acacia.Engine.Generated.{helperName}.Encode(in message);");
                sb.AppendLine($"            return global::Acacia.Engine.Networking.Network.SendRaw(new global::Acacia.Engine.Networking.ClientId(connection), global::Acacia.Engine.Generated.{helperName}.MessageTypeId, (global::Acacia.Engine.Networking.ChannelKind)channel, bytes);");
                sb.AppendLine("        }");
                sb.AppendLine();
                sb.AppendLine($"        /// <summary>Broadcast <see cref=\"{m.FullyQualifiedName}\"/> to all peers.</summary>");
                sb.AppendLine($"        internal static uint Broadcast(in {m.CodeQualifiedName} message, byte channel = {m.DefaultChannel})");
                sb.AppendLine("        {");
                sb.AppendLine($"            byte[] bytes = global::Acacia.Engine.Generated.{helperName}.Encode(in message);");
                sb.AppendLine($"            return global::Acacia.Engine.Networking.Network.BroadcastRaw(global::Acacia.Engine.Generated.{helperName}.MessageTypeId, (global::Acacia.Engine.Networking.ChannelKind)channel, bytes);");
                sb.AppendLine("        }");
                sb.AppendLine();
            }
        }

        private static void EmitRpcDispatchers(StringBuilder sb, List<NetworkScriptInfo> scripts)
        {
            sb.AppendLine("        // -------- per-RPC dispatchers --------");
            sb.AppendLine("        // Each [ServerRpc] / [ClientRpc] method produces an internal helper that");
            sb.AppendLine("        // postcard-encodes its parameters and forwards the bytes through");
            sb.AppendLine("        // Network.SendRpcRaw so the active session backend owns transport.");
            foreach (NetworkScriptInfo s in scripts)
            {
                foreach (RpcMethodInfo r in s.RpcMethods)
                {
                    string fnName = "Rpc_" + SanitizeIdent(s.FullyQualifiedName) + "_" + SanitizeIdent(r.MethodName);
                    string paramSig = string.Join(", ",
                        r.Parameters.Select(p => p.CodeType + " " + p.Name));
                    string targetParam = r.Direction == RpcDirection.ClientRpc
                        ? "byte targetKind = " + (r.RpcTargetExpression != null
                            ? GetRpcTargetByteLiteral(r.RpcTargetExpression)
                            : "0") + ", ulong targetConn = 0UL"
                        : "ulong serverConn = 0UL";
                    string commaIfArgs = paramSig.Length > 0 ? ", " : string.Empty;
                    sb.AppendLine($"        /// <summary>");
                    sb.AppendLine($"        /// Dispatch the {(r.Direction == RpcDirection.ServerRpc ? "ServerRpc" : "ClientRpc")} <c>{r.MethodName}</c>");
                    sb.AppendLine($"        /// declared on <see cref=\"{s.FullyQualifiedName}\"/> over the FFI.");
                    sb.AppendLine($"        /// </summary>");
                    sb.AppendLine($"        internal static uint {fnName}({paramSig}{commaIfArgs}{targetParam})");
                    sb.AppendLine("        {");
                    sb.AppendLine("            PostcardWriter w = new PostcardWriter(64);");
                    foreach (RpcParameterInfo p in r.Parameters)
                    {
                        sb.AppendLine("            " + EmitEncodeStatement("w", p.Name, p.Classification, indent: ""));
                    }
                    sb.AppendLine("            byte[] bytes = w.ToArray();");
                    if (r.Direction == RpcDirection.ClientRpc)
                    {
                        sb.AppendLine("            byte ffiTargetKind = ToFfiClientRpcTarget(targetKind, targetConn);");
                    }
                    if (r.Direction == RpcDirection.ClientRpc)
                    {
                        sb.AppendLine($"            return global::Acacia.Engine.Networking.Network.SendRpcRaw(0x{r.DispatchId:X16}UL, ffiTargetKind, targetConn, bytes);");
                    }
                    else
                    {
                        sb.AppendLine($"            return global::Acacia.Engine.Networking.Network.SendRpcRaw(0x{r.DispatchId:X16}UL, /*Server=*/0, serverConn, bytes);");
                    }
                    sb.AppendLine("        }");
                    sb.AppendLine();
                }
            }
            sb.AppendLine("        private static byte ToFfiClientRpcTarget(byte rpcTarget, ulong targetConn)");
            sb.AppendLine("        {");
            sb.AppendLine("            return rpcTarget switch");
            sb.AppendLine("            {");
            sb.AppendLine("                0 => 1, // RpcTarget.All -> FFI All");
            sb.AppendLine("                3 when targetConn != 0UL => 0, // RpcTarget.Single -> FFI Single");
            sb.AppendLine("                3 when global::Acacia.Engine.Networking.Network.IsHost => 0, // ClientId.None is the local host");
            sb.AppendLine("                3 => throw new global::System.ArgumentException(\"RpcTarget.Single requires a non-zero targetConn unless the target is the local host.\", nameof(targetConn)),");
            sb.AppendLine("                1 or 2 => throw new global::System.InvalidOperationException(\"RpcTarget.Owner/Others must be resolved to Single or All before crossing the C ABI.\"),");
            sb.AppendLine("                _ => throw new global::System.ArgumentOutOfRangeException(nameof(rpcTarget), rpcTarget, \"Invalid RpcTarget discriminant.\"),");
            sb.AppendLine("            };");
            sb.AppendLine("        }");
            sb.AppendLine();
        }

        private static string GetRpcTargetByteLiteral(string expr)
        {
            int dot = expr.LastIndexOf('.');
            string suffix = dot >= 0 ? expr.Substring(dot + 1) : expr;
            return suffix switch
            {
                "All" => "0",
                "Owner" => "1",
                "Others" => "2",
                "Single" => "3",
                _ => "0",
            };
        }

        private static void EmitSideRestrictionHelpers(StringBuilder sb, List<NetworkScriptInfo> scripts)
        {
            sb.AppendLine("        /// <summary>");
            sb.AppendLine("        /// Returns the side-restriction byte for a script type id:");
            sb.AppendLine("        /// 0 = Server, 1 = Client, 255 = no restriction. The sibling");
            sb.AppendLine("        /// Network-static-API uses this to mask CallbackMask on the wrong side.");
            sb.AppendLine("        /// </summary>");
            sb.AppendLine("        public static byte ScriptSide(ulong scriptTypeId)");
            sb.AppendLine("        {");
            bool any = false;
            foreach (NetworkScriptInfo s in scripts)
            {
                if (s.SideRestriction == null) continue;
                byte side = s.SideRestriction == NetworkSide.Server ? (byte)0 : (byte)1;
                if (!any)
                {
                    sb.AppendLine("            switch (scriptTypeId)");
                    sb.AppendLine("            {");
                    any = true;
                }
                sb.AppendLine($"                case 0x{s.ScriptTypeId:X16}UL: return {side};");
            }
            if (any)
            {
                sb.AppendLine("                default: return 255;");
                sb.AppendLine("            }");
            }
            else
            {
                sb.AppendLine("            return 255;");
            }
            sb.AppendLine("        }");
        }

        // -----------------------------------------------------------------
        // Per-message helper class emitter ({Type}_Net.MessageTypeId/Encode/Decode)
        // -----------------------------------------------------------------

        private static void EmitMessageHelper(StringBuilder sb, NetMessageInfo m)
        {
            string helperName = m.SimpleName + "_Net";
            sb.AppendLine($"    /// <summary>");
            sb.AppendLine($"    /// Generated codec for <see cref=\"{m.FullyQualifiedName}\"/>.");
            sb.AppendLine($"    /// MessageTypeId = xxh3-64(\"{m.PathName}\").");
            sb.AppendLine($"    /// </summary>");
            sb.AppendLine($"    internal static class {helperName}");
            sb.AppendLine("    {");
            sb.AppendLine($"        public const ulong MessageTypeId = 0x{m.MessageTypeId:X16}UL;");
            sb.AppendLine();
            sb.AppendLine($"        public static byte[] Encode(in {m.CodeQualifiedName} message)");
            sb.AppendLine("        {");
            sb.AppendLine("            PostcardWriter w = new PostcardWriter(64);");
            foreach (NetFieldInfo f in m.Fields)
            {
                sb.AppendLine("            " + EmitEncodeStatement("w", "message." + f.Name, f, indent: ""));
            }
            sb.AppendLine("            return w.ToArray();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine($"        public static {m.CodeQualifiedName} Decode(ReadOnlySpan<byte> bytes)");
            sb.AppendLine("        {");
            sb.AppendLine("            PostcardReader r = new PostcardReader(bytes);");
            sb.AppendLine($"            {m.CodeQualifiedName} result = default!;");
            foreach (NetFieldInfo f in m.Fields)
            {
                sb.AppendLine("            " + EmitDecodeStatement("r", "result." + f.Name, f, indent: ""));
            }
            sb.AppendLine("            if (!r.IsExhausted)");
            sb.AppendLine($"                throw new global::System.InvalidOperationException(\"PostcardReader: trailing bytes after {Escape(m.FullyQualifiedName)}.\");");
            sb.AppendLine("            return result;");
            sb.AppendLine("        }");
            sb.AppendLine("    }");
        }

        // -----------------------------------------------------------------
        // Encode / decode statement emission
        // -----------------------------------------------------------------

        private static string EmitEncodeStatement(string writer, string lhs, NetFieldInfo field, string indent)
        {
            switch (field.Kind)
            {
                case NetFieldKind.U8: return $"{writer}.WriteU8({lhs});";
                case NetFieldKind.I8: return $"{writer}.WriteI8({lhs});";
                case NetFieldKind.U16: return $"{writer}.WriteU16({lhs});";
                case NetFieldKind.I16: return $"{writer}.WriteI16({lhs});";
                case NetFieldKind.U32: return $"{writer}.WriteU32({lhs});";
                case NetFieldKind.I32: return $"{writer}.WriteI32({lhs});";
                case NetFieldKind.U64: return $"{writer}.WriteU64({lhs});";
                case NetFieldKind.I64: return $"{writer}.WriteI64({lhs});";
                case NetFieldKind.F32: return $"{writer}.WriteF32({lhs});";
                case NetFieldKind.F64: return $"{writer}.WriteF64({lhs});";
                case NetFieldKind.Bool: return $"{writer}.WriteBool({lhs});";
                case NetFieldKind.String: return $"{writer}.WriteString({lhs});";
                case NetFieldKind.Enum:
                    return $"{writer}.WriteEnumDiscriminant(global::System.Convert.ToUInt32({lhs}));";
                case NetFieldKind.Array:
                case NetFieldKind.List:
                    {
                        string countExpr = field.Kind == NetFieldKind.Array ? $"{lhs}.Length" : $"{lhs}.Count";
                        StringBuilder b = new StringBuilder();
                        b.Append("{ if (").Append(lhs).Append(" is null) throw new global::System.InvalidOperationException(\"NetMessage field '")
                            .Append(Escape(field.Name)).Append("' is null.\"); ")
                            .Append("var __c = ").Append(countExpr).Append("; ")
                            .Append(writer).Append(".WriteSeqLen(__c); ")
                            .Append("if (__c > 0) for (int __i = 0; __i < __c; __i++) ")
                            .Append(EmitEncodeSimpleElement(writer, $"{lhs}[__i]", field.ElementKind!.Value))
                            .Append(" }");
                        return b.ToString();
                    }
                case NetFieldKind.OptionValue:
                    {
                        StringBuilder b = new StringBuilder();
                        b.Append("{ if (").Append(lhs).Append(".HasValue) { ")
                            .Append(writer).Append(".WriteOptionTag(true); ")
                            .Append(EmitEncodeSimpleElement(writer, $"{lhs}.Value", field.ElementKind!.Value))
                            .Append(" } else { ").Append(writer).Append(".WriteOptionTag(false); } }");
                        return b.ToString();
                    }
                case NetFieldKind.Vector2:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); }}";
                case NetFieldKind.Vector3:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); {writer}.WriteF32(__v.Z); }}";
                case NetFieldKind.Vector4:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); {writer}.WriteF32(__v.Z); {writer}.WriteF32(__v.W); }}";
                case NetFieldKind.Quaternion:
                    return $"{{ var __v = {lhs}; {writer}.WriteF32(__v.X); {writer}.WriteF32(__v.Y); {writer}.WriteF32(__v.Z); {writer}.WriteF32(__v.W); }}";
                default:
                    return "/* unsupported field kind: " + field.Kind + " */";
            }
        }
    }
}
