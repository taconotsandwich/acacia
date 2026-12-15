// Roslyn incremental source generator that discovers the user's networking
// surface and emits NetworkRegistration.g.cs:
//
//   - [NetMessage], [ServerRpc(derive)], [ClientRpc(derive)] structs:
//     generate a {Type}_Net helper with MessageTypeId (the type id of the
//     canonical type name) plus Encode/Decode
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
// MessageTypeId computation: xxh64 (seed 0) of the canonical type name
// (GeneratorTypes.CanonicalName, e.g. "Game.Combat.RequestFire"), the same
// hash Rust's MessageTypeId::from_path applies to "{module_path}::{TypeName}".

using System.Collections.Generic;
using System.Linq;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator
    {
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
            U8,
            I8,
            U16,
            I16,
            U32,
            I32,
            U64,
            I64,
            F32,
            F64,
            Bool,
            String,
            Enum,
            Array,
            List,
            OptionValue,

            // W8.5 A3: System.Numerics math types encoded as N consecutive f32s.
            // Wire layout matches the Rust side's postcard sequential
            // f32 encoding for `glam::Vec2/3/4 / Quat`.
            Vector2,
            Vector3,
            Vector4,
            Quaternion,

            // Engine and framework value types with one runtime wire form each
            // (Engine/Networking/AcaciaNetPostcard.EngineTypes.cs). Every kind but
            // AssetRef is written and read by the runtime method named for it.
            EntityRef,
            AssetRef,
            Color,
            Guid,
            Color32,
            Vector2Int,
            Vector3Int,
            Rect,
            RectInt,
            Matrix4x4,

            // A [Serializable] struct with its own codec (NetworkingGenerator.Codecs.cs).
            Struct,

            // A struct that implements INetSerializable and writes and reads
            // itself (Engine/Networking/NetSerializable.cs).
            NetSerializable,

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

        /// <summary>A message field or property and how it goes on the wire.</summary>
        private sealed class NetFieldInfo
        {
            public string Name { get; }
            public bool IsProperty { get; }
            public NetWireType Type { get; }

            public NetFieldInfo(string name, bool isProperty, NetWireType type)
            {
                Name = name;
                IsProperty = isProperty;
                Type = type;
            }
        }

        private sealed class NetMessageInfo
        {
            public string FullyQualifiedName { get; }
            public string CodeQualifiedName { get; }
            public string SimpleName { get; }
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
                ulong messageTypeId,
                NetMessageKind kind,
                bool isStruct,
                bool implementsINetMessage,
                byte defaultChannel,
                List<NetFieldInfo> fields,
                List<NetFieldViolation> fieldViolations,
                Location declLocation
            )
            {
                FullyQualifiedName = fullyQualifiedName;
                CodeQualifiedName = codeQualifiedName;
                SimpleName = simpleName;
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
            public List<RpcDeclarationViolation> RpcDeclarationViolations { get; set; } =
                new List<RpcDeclarationViolation>();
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
                List<RpcParamViolation> rpcParamViolations
            )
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

            public NetworkScriptInfo WithRpcMethods(
                List<RpcMethodInfo> rpcMethods,
                List<RpcParamViolation> rpcParamViolations
            )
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
                    rpcParamViolations
                )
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
            public ulong Signature =>
                XxHash3.HashUtf8(
                    "acacia.rpc:" + string.Join(",", Parameters.Select(p => RpcWireType(p.Classification!)))
                );
            public bool RequireOwner { get; set; }
            public bool Predict { get; set; }
            public bool HasContext { get; set; }

            public RpcMethodInfo(
                string methodName,
                RpcDirection direction,
                string? rpcTargetExpression,
                List<RpcParameterInfo> parameters,
                string path,
                ulong dispatchId
            )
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
            public NetWireType? Classification { get; }

            /// <summary>Why the wire cannot send the type, when it is unclassified.</summary>
            public string UnsupportedReason { get; }

            /// <summary>The parameter's type as written, bound again for input frames.</summary>
            public TypeSyntax? TypeSyntax { get; }
            public Location Location { get; }

            public RpcParameterInfo(
                string name,
                string codeType,
                NetWireType? classification,
                string unsupportedReason,
                TypeSyntax? typeSyntax,
                Location location
            )
            {
                Name = name;
                CodeType = codeType;
                Classification = classification;
                UnsupportedReason = unsupportedReason;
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

            /// <summary>Why the wire cannot send the type.</summary>
            public string Reason { get; }
            public Location Location { get; }

            public NetFieldViolation(string fieldName, string typeDisplay, string reason, Location location)
            {
                FieldName = fieldName;
                TypeDisplay = typeDisplay;
                Reason = reason;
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

        // An RPC parameter whose type the wire cannot send, surfaced as ACASER001.
        private sealed class RpcParamViolation
        {
            public string ParamName { get; }
            public string MethodName { get; }
            public string TypeDisplay { get; }

            /// <summary>Why the wire cannot send the type.</summary>
            public string Reason { get; }
            public Location Location { get; }

            public RpcParamViolation(
                string paramName,
                string methodName,
                string typeDisplay,
                string reason,
                Location location
            )
            {
                ParamName = paramName;
                MethodName = methodName;
                TypeDisplay = typeDisplay;
                Reason = reason;
                Location = location;
            }
        }
    }
}
