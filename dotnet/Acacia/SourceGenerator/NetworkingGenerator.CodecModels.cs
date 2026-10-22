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

using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator     {

        private static string EmitEncodeSimpleElement(string writer, string lhs, NetFieldKind kind)
        {
            switch (kind)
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
                default: return "/* unsupported element kind */";
            }
        }

        private static string EmitDecodeStatement(string reader, string lhs, NetFieldInfo field, string indent)
        {
            switch (field.Kind)
            {
                case NetFieldKind.U8: return $"{lhs} = {reader}.ReadU8();";
                case NetFieldKind.I8: return $"{lhs} = {reader}.ReadI8();";
                case NetFieldKind.U16: return $"{lhs} = {reader}.ReadU16();";
                case NetFieldKind.I16: return $"{lhs} = {reader}.ReadI16();";
                case NetFieldKind.U32: return $"{lhs} = {reader}.ReadU32();";
                case NetFieldKind.I32: return $"{lhs} = {reader}.ReadI32();";
                case NetFieldKind.U64: return $"{lhs} = {reader}.ReadU64();";
                case NetFieldKind.I64: return $"{lhs} = {reader}.ReadI64();";
                case NetFieldKind.F32: return $"{lhs} = {reader}.ReadF32();";
                case NetFieldKind.F64: return $"{lhs} = {reader}.ReadF64();";
                case NetFieldKind.Bool: return $"{lhs} = {reader}.ReadBool();";
                case NetFieldKind.String: return $"{lhs} = {reader}.ReadString();";
                case NetFieldKind.Enum:
                    return $"{lhs} = ({field.CodeType}){reader}.ReadEnumDiscriminant();";
                case NetFieldKind.Array:
                    {
                        StringBuilder b = new StringBuilder();
                        b.Append("{ int __c = ").Append(reader).Append(".ReadSeqLen(); ")
                            .Append("if (__c > ").Append(reader).Append(".Remaining) throw new global::System.InvalidOperationException(\"Sequence exceeds remaining RPC payload.\"); ")
                            .Append(lhs).Append(" = new ").Append(field.ElementCodeType).Append("[__c]; ")
                            .Append("for (int __i = 0; __i < __c; __i++) ")
                            .Append(EmitDecodeSimpleElement(reader, $"{lhs}[__i]", field.ElementKind!.Value, field.ElementCodeType))
                            .Append(" }");
                        return b.ToString();
                    }
                case NetFieldKind.List:
                    {
                        StringBuilder b = new StringBuilder();
                        b.Append("{ int __c = ").Append(reader).Append(".ReadSeqLen(); ")
                            .Append("if (__c > ").Append(reader).Append(".Remaining) throw new global::System.InvalidOperationException(\"Sequence exceeds remaining RPC payload.\"); ")
                            .Append(lhs).Append(" = new ").Append(field.CodeType).Append("(__c); ")
                            .Append("for (int __i = 0; __i < __c; __i++) { ")
                            .Append(field.ElementCodeType).Append(" __e = default; ")
                            .Append(EmitDecodeSimpleElement(reader, "__e", field.ElementKind!.Value, field.ElementCodeType))
                            .Append(" ").Append(lhs).Append(".Add(__e); } }");
                        return b.ToString();
                    }
                case NetFieldKind.OptionValue:
                    {
                        StringBuilder b = new StringBuilder();
                        b.Append("{ if (").Append(reader).Append(".ReadOptionTag()) { ")
                            .Append(field.ElementCodeType).Append(" __v = default; ")
                            .Append(EmitDecodeSimpleElement(reader, "__v", field.ElementKind!.Value, field.ElementCodeType))
                            .Append(" ").Append(lhs).Append(" = __v; } else { ").Append(lhs).Append(" = null; } }");
                        return b.ToString();
                    }
                case NetFieldKind.Vector2:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); {lhs} = new global::System.Numerics.Vector2(__x, __y); }}";
                case NetFieldKind.Vector3:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); float __z = {reader}.ReadF32(); {lhs} = new global::System.Numerics.Vector3(__x, __y, __z); }}";
                case NetFieldKind.Vector4:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); float __z = {reader}.ReadF32(); float __w = {reader}.ReadF32(); {lhs} = new global::System.Numerics.Vector4(__x, __y, __z, __w); }}";
                case NetFieldKind.Quaternion:
                    return $"{{ float __x = {reader}.ReadF32(); float __y = {reader}.ReadF32(); float __z = {reader}.ReadF32(); float __w = {reader}.ReadF32(); {lhs} = new global::System.Numerics.Quaternion(__x, __y, __z, __w); }}";
                case NetFieldKind.InputFrame:
                    return $"{lhs} = {field.CodeType}.ReadRpc(ref {reader});";
                default:
                    return "/* unsupported field kind: " + field.Kind + " */";
            }
        }

        private static string EmitDecodeSimpleElement(string reader, string lhs, NetFieldKind kind, string? codeType)
        {
            switch (kind)
            {
                case NetFieldKind.U8: return $"{lhs} = {reader}.ReadU8();";
                case NetFieldKind.I8: return $"{lhs} = {reader}.ReadI8();";
                case NetFieldKind.U16: return $"{lhs} = {reader}.ReadU16();";
                case NetFieldKind.I16: return $"{lhs} = {reader}.ReadI16();";
                case NetFieldKind.U32: return $"{lhs} = {reader}.ReadU32();";
                case NetFieldKind.I32: return $"{lhs} = {reader}.ReadI32();";
                case NetFieldKind.U64: return $"{lhs} = {reader}.ReadU64();";
                case NetFieldKind.I64: return $"{lhs} = {reader}.ReadI64();";
                case NetFieldKind.F32: return $"{lhs} = {reader}.ReadF32();";
                case NetFieldKind.F64: return $"{lhs} = {reader}.ReadF64();";
                case NetFieldKind.Bool: return $"{lhs} = {reader}.ReadBool();";
                case NetFieldKind.String: return $"{lhs} = {reader}.ReadString();";
                default: return "/* unsupported element kind */";
            }
        }

        private static string SanitizeIdent(string s)
        {
            StringBuilder sb = new StringBuilder(s.Length);
            for (int i = 0; i < s.Length; i++)
            {
                char c = s[i];
                bool valid = i == 0
                    ? c == '_' || char.IsLetter(c)
                    : c == '_' || char.IsLetterOrDigit(c);
                sb.Append(valid ? c : '_');
            }
            return sb.Length == 0 ? "_" : sb.ToString();
        }

        private static string Escape(string s)
        {
            return s.Replace("\\", "\\\\").Replace("\"", "\\\"");
        }

        // -----------------------------------------------------------------
        // Data classes
        // -----------------------------------------------------------------

        private enum NetMessageKind
        {
            Message,
            ServerRpcType,
            ClientRpcType,
        }

        private enum NetFieldKind
        {
            U8, I8, U16, I16, U32, I32, U64, I64, F32, F64, Bool, String,
            Enum, Array, List, OptionValue,
            // W8.5 A3: System.Numerics math types encoded as N consecutive f32s.
            // Wire layout matches the Rust side's postcard sequential
            // f32 encoding for `glam::Vec2/3/4 / Quat`.
            Vector2, Vector3, Vector4, Quaternion,
            // A FixedStep frame the input generator emits, which writes and
            // reads itself (NetworkingGenerator.InputFrames.cs).
            InputFrame,
        }

        private enum NetworkSide
        {
            Server,
            Client,
        }

        private enum RpcDirection
        {
            ServerRpc,
            ClientRpc,
        }

        private sealed class NetFieldInfo
        {
            public string Name { get; }
            public NetFieldKind Kind { get; }
            public NetFieldKind? ElementKind { get; }
            public bool IsProperty { get; }
            public string? ElementCodeType { get; }
            public string CodeType { get; }
            public string? EnumUnderlying { get; }
            /// <summary>An input frame's layout hash, which joins the RPC signature.</summary>
            public ulong LayoutHash { get; set; }

            public NetFieldInfo(
                string name,
                NetFieldKind kind,
                NetFieldKind? elementKind,
                bool IsProperty,
                string? elementCodeType,
                string codeType,
                string? enumUnderlying)
            {
                Name = name;
                Kind = kind;
                ElementKind = elementKind;
                this.IsProperty = IsProperty;
                ElementCodeType = elementCodeType;
                CodeType = codeType;
                EnumUnderlying = enumUnderlying;
            }
        }

        private sealed class NetMessageInfo
        {
            public string FullyQualifiedName { get; }
            public string CodeQualifiedName { get; }
            public string SimpleName { get; }
            public string PathName { get; }
            public ulong MessageTypeId { get; }
            public NetMessageKind Kind { get; }
            public bool IsStruct { get; }
            public bool ImplementsINetMessage { get; }
            public byte DefaultChannel { get; }
            public List<NetFieldInfo> Fields { get; }
            public List<NetFieldViolation> FieldViolations { get; }
            public Location DeclarationLocation { get; }

            public NetMessageInfo(
                string fullyQualifiedName,
                string codeQualifiedName,
                string simpleName,
                string pathName,
                ulong messageTypeId,
                NetMessageKind kind,
                bool isStruct,
                bool implementsINetMessage,
                byte defaultChannel,
                List<NetFieldInfo> fields,
                List<NetFieldViolation> fieldViolations,
                Location declLocation)
            {
                FullyQualifiedName = fullyQualifiedName;
                CodeQualifiedName = codeQualifiedName;
                SimpleName = simpleName;
                PathName = pathName;
                MessageTypeId = messageTypeId;
                Kind = kind;
                IsStruct = isStruct;
                ImplementsINetMessage = implementsINetMessage;
                DefaultChannel = defaultChannel;
                Fields = fields;
                FieldViolations = fieldViolations;
                DeclarationLocation = declLocation;
            }
        }

        private sealed class NetworkScriptInfo
        {
            public string FullyQualifiedName { get; }
            public string CodeQualifiedName { get; }
            public string Namespace { get; set; } = string.Empty;
            public string ClassName { get; set; } = string.Empty;
            public List<RpcDeclarationViolation> RpcDeclarationViolations { get; set; } = new List<RpcDeclarationViolation>();
            public ulong? NetworkTypeId { get; set; }
            public ulong ScriptTypeId { get; }
            public bool InheritsAcaciaScript { get; }
            public NetworkSide? SideRestriction { get; }
            public List<RpcMethodInfo> RpcMethods { get; }
            public List<SideMethodInfo> SideMethods { get; }
            public List<RpcMethodViolation> RpcReturnViolations { get; }
            public List<SideAttributeViolation> SideAttributeViolations { get; }
            public List<RpcParamViolation> RpcParamViolations { get; }

            public NetworkScriptInfo(
                string fullyQualifiedName,
                string codeQualifiedName,
                ulong scriptTypeId,
                bool inheritsAcaciaScript,
                NetworkSide? sideRestriction,
                List<RpcMethodInfo> rpcMethods,
                List<SideMethodInfo> sideMethods,
                List<RpcMethodViolation> rpcReturnViolations,
                List<SideAttributeViolation> sideAttributeViolations,
                List<RpcParamViolation> rpcParamViolations)
            {
                FullyQualifiedName = fullyQualifiedName;
                CodeQualifiedName = codeQualifiedName;
                ScriptTypeId = scriptTypeId;
                InheritsAcaciaScript = inheritsAcaciaScript;
                SideRestriction = sideRestriction;
                RpcMethods = rpcMethods;
                SideMethods = sideMethods;
                RpcReturnViolations = rpcReturnViolations;
                SideAttributeViolations = sideAttributeViolations;
                RpcParamViolations = rpcParamViolations;
            }

            public NetworkScriptInfo WithRpcMethods(List<RpcMethodInfo> rpcMethods, List<RpcParamViolation> rpcParamViolations)
            {
                return new NetworkScriptInfo(
                    FullyQualifiedName,
                    CodeQualifiedName,
                    ScriptTypeId,
                    InheritsAcaciaScript,
                    SideRestriction,
                    rpcMethods,
                    SideMethods,
                    RpcReturnViolations,
                    SideAttributeViolations,
                    rpcParamViolations)
                {
                    Namespace = Namespace,
                    ClassName = ClassName,
                    RpcDeclarationViolations = RpcDeclarationViolations,
                    NetworkTypeId = NetworkTypeId,
                };
            }
        }

        private sealed class RpcMethodInfo
        {
            public string MethodName { get; }
            public RpcDirection Direction { get; }
            public string? RpcTargetExpression { get; }
            public List<RpcParameterInfo> Parameters { get; }
            public string Path { get; }
            public ulong DispatchId { get; }
            /// <summary>The hash of the parameters' wire types; valid once every parameter is classified.</summary>
            public ulong Signature => XxHash3.HashUtf8("acacia.rpc:" +
                string.Join(",", Parameters.Select(p => RpcWireType(p.Classification!))));
            public bool RequireOwner { get; set; }
            public bool Predict { get; set; }
            public bool HasContext { get; set; }

            public RpcMethodInfo(
                string methodName,
                RpcDirection direction,
                string? rpcTargetExpression,
                List<RpcParameterInfo> parameters,
                string path,
                ulong dispatchId)
            {
                MethodName = methodName;
                Direction = direction;
                RpcTargetExpression = rpcTargetExpression;
                Parameters = parameters;
                Path = path;
                DispatchId = dispatchId;
            }

            public RpcMethodInfo WithParameters(List<RpcParameterInfo> parameters)
            {
                return new RpcMethodInfo(MethodName, Direction, RpcTargetExpression, parameters, Path, DispatchId)
                {
                    RequireOwner = RequireOwner,
                    Predict = Predict,
                    HasContext = HasContext,
                };
            }
        }

        private sealed class RpcDeclarationViolation
        {
            public string Reason { get; }
            public Location Location { get; }
            public RpcDeclarationViolation(string reason, Location location)
            {
                Reason = reason;
                Location = location;
            }
        }

        private sealed class RpcParameterInfo
        {
            public string Name { get; }
            public string CodeType { get; }
            /// <summary>
            /// How the parameter goes on the wire, or null while it has a type
            /// no codec knows, which may be an input frame this compilation
            /// does not have yet.
            /// </summary>
            public NetFieldInfo? Classification { get; }
            /// <summary>The parameter's type as written, bound again for input frames.</summary>
            public TypeSyntax? TypeSyntax { get; }
            public Location Location { get; }

            public RpcParameterInfo(string name, string codeType, NetFieldInfo? classification, TypeSyntax? typeSyntax, Location location)
            {
                Name = name;
                CodeType = codeType;
                Classification = classification;
                TypeSyntax = typeSyntax;
                Location = location;
            }
        }

        private sealed class SideMethodInfo
        {
            public string MethodName { get; }
            public NetworkSide Side { get; }

            public SideMethodInfo(string methodName, NetworkSide side)
            {
                MethodName = methodName;
                Side = side;
            }
        }

        private sealed class NetFieldViolation
        {
            public string FieldName { get; }
            public string TypeDisplay { get; }
            public Location Location { get; }

            public NetFieldViolation(string fieldName, string typeDisplay, Location location)
            {
                FieldName = fieldName;
                TypeDisplay = typeDisplay;
                Location = location;
            }
        }

        private sealed class RpcMethodViolation
        {
            public string MethodName { get; }
            public string AttributeName { get; }
            public string ReturnType { get; }
            public Location Location { get; }

            public RpcMethodViolation(string methodName, string attributeName, string returnType, Location location)
            {
                MethodName = methodName;
                AttributeName = attributeName;
                ReturnType = returnType;
                Location = location;
            }
        }

        private sealed class SideAttributeViolation
        {
            public string AttributeName { get; }
            public Location Location { get; }

            public SideAttributeViolation(string attributeName, Location location)
            {
                AttributeName = attributeName;
                Location = location;
            }
        }

        // W8.5 A3: an RPC parameter whose type ClassifyNetField could not
        // resolve. Surfaced as ACACIA104 below.
        private sealed class RpcParamViolation
        {
            public string ParamName { get; }
            public string MethodName { get; }
            public string TypeDisplay { get; }
            public Location Location { get; }

            public RpcParamViolation(string paramName, string methodName, string typeDisplay, Location location)
            {
                ParamName = paramName;
                MethodName = methodName;
                TypeDisplay = typeDisplay;
                Location = location;
            }
        }
    }
}
