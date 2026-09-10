using System.Linq;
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
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.SourceGenerator
{
    public partial class NetworkingGenerator     {

        /// <summary>
        /// W8.5 A3: classify a `System.Numerics.Vector2/3/4` or
        /// `System.Numerics.Quaternion` so [NetMessage] fields and RPC
        /// parameters can use them. The wire format is N sequential f32s
        /// (X, then Y, then Z, then W as applicable) matching the Rust
        /// side's `postcard::to_allocvec(&glam::Vec3)`.
        /// </summary>
        private static NetFieldKind? ClassifyMathStruct(ITypeSymbol type)
        {
            if (type is not INamedTypeSymbol named) return null;
            // Resolve via fully-qualified name so a `using System.Numerics`
            // doesn't fool us into matching the wrong type.
            string fqn = named.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            return fqn switch
            {
                "global::System.Numerics.Vector2" => NetFieldKind.Vector2,
                "global::System.Numerics.Vector3" => NetFieldKind.Vector3,
                "global::System.Numerics.Vector4" => NetFieldKind.Vector4,
                "global::System.Numerics.Quaternion" => NetFieldKind.Quaternion,
                _ => null,
            };
        }

        private static NetFieldKind? ClassifySimple(ITypeSymbol type)
        {
            switch (type.SpecialType)
            {
                case SpecialType.System_Byte: return NetFieldKind.U8;
                case SpecialType.System_SByte: return NetFieldKind.I8;
                case SpecialType.System_UInt16: return NetFieldKind.U16;
                case SpecialType.System_Int16: return NetFieldKind.I16;
                case SpecialType.System_UInt32: return NetFieldKind.U32;
                case SpecialType.System_Int32: return NetFieldKind.I32;
                case SpecialType.System_UInt64: return NetFieldKind.U64;
                case SpecialType.System_Int64: return NetFieldKind.I64;
                case SpecialType.System_Single: return NetFieldKind.F32;
                case SpecialType.System_Double: return NetFieldKind.F64;
                case SpecialType.System_Boolean: return NetFieldKind.Bool;
                case SpecialType.System_String: return NetFieldKind.String;
            }
            return null;
        }

        private static string DisplayType(ITypeSymbol type)
        {
            return type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
        }

        // -----------------------------------------------------------------
        // RPC method / side-restricted class discovery
        // -----------------------------------------------------------------

        private static NetworkScriptInfo? GetNetworkScriptInfo(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax decl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(decl) is not INamedTypeSymbol symbol)
                return null;
            if (symbol.DeclaringSyntaxReferences[0].GetSyntax() != decl)
                return null;
            List<RpcDeclarationViolation> declarationViolations = new List<RpcDeclarationViolation>();

            // Collect attributes that we care about.
            bool isServerOnly = false;
            bool isClientOnly = false;
            string? networkContract = null;
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (IsEngineAttribute(attr, "NetworkContractAttribute"))
                {
                    if (attr.ConstructorArguments.Length == 1 &&
                        attr.ConstructorArguments[0].Value is string contract &&
                        !string.IsNullOrWhiteSpace(contract))
                        networkContract = contract;
                    else
                        declarationViolations.Add(new RpcDeclarationViolation(
                            "NetworkContract must be a nonempty common wire name.", decl.Identifier.GetLocation()));
                }
                if (IsEngineAttribute(attr, "ServerOnlyAttribute")) isServerOnly = true;
                if (IsEngineAttribute(attr, "ClientOnlyAttribute")) isClientOnly = true;
            }

            // Collect [ServerRpc] / [ClientRpc] / [Server] / [Client] methods.
            List<RpcMethodInfo> rpcMethods = new List<RpcMethodInfo>();
            List<SideMethodInfo> sideMethods = new List<SideMethodInfo>();
            List<RpcMethodViolation> rpcReturnViolations = new List<RpcMethodViolation>();
            // W8.5 A3: ACACIA104 — unsupported RPC parameter type.
            List<RpcParamViolation> rpcParamViolations = new List<RpcParamViolation>();
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IMethodSymbol method) continue;
                if (method.MethodKind != MethodKind.Ordinary) continue;


                bool isServerRpc = false;
                bool isClientRpc = false;
                bool requireOwner = true;
                bool predict = false;
                string? rpcTargetExpr = null;
                bool isServer = false;
                bool isClient = false;

                foreach (AttributeData attr in method.GetAttributes())
                {
                    if (IsEngineAttribute(attr, "ServerRpcAttribute"))
                    {
                        isServerRpc = true;
                        foreach (KeyValuePair<string, TypedConstant> kv in attr.NamedArguments)
                        {
                            if (kv.Key == "RequireOwner" && kv.Value.Value is bool value)
                                requireOwner = value;
                            if (kv.Key == "Predict" && kv.Value.Value is bool predicted)
                                predict = predicted;
                        }
                    }
                    else if (IsEngineAttribute(attr, "ClientRpcAttribute"))
                    {
                        isClientRpc = true;
                        // Parse named `target` (RpcTarget enum) -- emit verbatim.
                        foreach (KeyValuePair<string, TypedConstant> kv in attr.NamedArguments)
                        {
                            if (kv.Key == "target" || kv.Key == "Target")
                            {
                                rpcTargetExpr = FormatRpcTargetValue(kv.Value);
                            }
                        }
                        if (attr.ConstructorArguments.Length >= 1)
                        {
                            rpcTargetExpr ??= FormatRpcTargetValue(attr.ConstructorArguments[0]);
                        }
                    }
                    else if (IsEngineAttribute(attr, "ServerAttribute")) { isServer = true; }
                    else if (IsEngineAttribute(attr, "ClientAttribute")) { isClient = true; }
                }

                if (isServerRpc || isClientRpc)
                {
                    if (!InheritsFromAcaciaScript(symbol) || symbol.IsAbstract ||
                        symbol.IsGenericType || symbol.ContainingType != null ||
                        !decl.Modifiers.Any(SyntaxKind.PartialKeyword) ||
                        method.IsStatic || method.IsAsync || method.IsGenericMethod ||
                        method.IsAbstract || method.IsVirtual || method.IsOverride ||
                        method.Parameters.Any(p => p.RefKind != RefKind.None) ||
                        symbol.GetMembers(method.Name).OfType<IMethodSymbol>().Count() != 1 ||
                        symbol.GetMembers("Send" + method.Name).Length != 0 ||
                        (isServerRpc && isClientRpc) || (predict && !requireOwner))
                    {
                        declarationViolations.Add(new RpcDeclarationViolation(
                            $"RPC '{method.Name}' requires a non-generic top-level partial AcaciaScript and one synchronous instance method without overloads, virtual dispatch, ref parameters, or a conflicting Send{method.Name} member.",
                            method.Locations[0]));
                        continue;
                    }
                    // Method must return void.
                    if (!method.ReturnsVoid)
                    {
                        Location vloc = method.Locations.Length > 0
                            ? method.Locations[0]
                            : decl.Identifier.GetLocation();
                        string attrName = isServerRpc ? "[ServerRpc]" : "[ClientRpc]";
                        rpcReturnViolations.Add(new RpcMethodViolation(
                            method.Name, attrName, DisplayType(method.ReturnType), vloc));
                        continue;
                    }

                    // Build parameter list + per-parameter encode strategy.
                    // W8.5 A3: previously an unsupported parameter type caused
                    // the RPC to be silently dropped from the table -- so the
                    // dispatcher never fired and the developer found out at
                    // runtime via "RPC just doesn't run". We now collect each
                    // unsupported parameter and emit ACACIA104 below.
                    List<RpcParameterInfo> parameters = new List<RpcParameterInfo>();
                    bool allOk = true;
                    bool hasContext = false;
                    foreach (IParameterSymbol p in method.Parameters)
                    {
                        if (p.Ordinal == 0 && DisplayType(p.Type) == "global::Acacia.Engine.Networking.RpcContext")
                        {
                            hasContext = true;
                            continue;
                        }
                        NetFieldInfo? cls = ClassifyNetField(p.Name, p.Type, null);
                        if (cls == null)
                        {
                            allOk = false;
                            Location ploc = p.Locations.Length > 0
                                ? p.Locations[0]
                                : (method.Locations.Length > 0 ? method.Locations[0] : decl.Identifier.GetLocation());
                            rpcParamViolations.Add(new RpcParamViolation(
                                p.Name, method.Name, DisplayType(p.Type), ploc));
                            // Continue collecting all bad params so the user sees them all.
                            continue;
                        }
                        parameters.Add(new RpcParameterInfo(p.Name, DisplayType(p.Type), cls));
                    }
                    if (!allOk) continue;

                    // Path-hash the dispatch id: "{Namespace}::{Class}::{Method}".
                    string ns = symbol.ContainingNamespace.IsGlobalNamespace
                        ? string.Empty
                        : symbol.ContainingNamespace.ToDisplayString();
                    string rpcPath = ns.Length > 0
                        ? ns + "::" + symbol.Name + "::" + method.Name
                        : symbol.Name + "::" + method.Name;
                    if (networkContract != null) rpcPath = networkContract + "::" + method.Name;
                    ulong dispatchId = XxHash3.HashUtf8(rpcPath);

                    rpcMethods.Add(new RpcMethodInfo(
                        method.Name,
                        isServerRpc ? RpcDirection.ServerRpc : RpcDirection.ClientRpc,
                        rpcTargetExpr,
                        parameters,
                        rpcPath,
                        dispatchId)
                    {
                        RequireOwner = isServerRpc && requireOwner,
                        Predict = predict,
                        HasContext = hasContext,
                        Signature = XxHash3.HashUtf8("acacia.rpc:" +
                            string.Join(",", parameters.Select(p => RpcWireType(p.Classification)))),
                    });
                }
                else if (isServer || isClient)
                {
                    sideMethods.Add(new SideMethodInfo(
                        method.Name, isServer ? NetworkSide.Server : NetworkSide.Client));
                }
            }

            // Bail if nothing to emit for this class.
            bool inheritsAcaciaScript = InheritsFromAcaciaScript(symbol);
            List<SideAttributeViolation> sideViolations = new List<SideAttributeViolation>();
            if ((isServerOnly || isClientOnly) && !inheritsAcaciaScript)
            {
                sideViolations.Add(new SideAttributeViolation(
                    isServerOnly ? "[ServerOnly]" : "[ClientOnly]",
                    decl.Identifier.GetLocation()));
            }

            if (networkContract != null && (!inheritsAcaciaScript || symbol.IsAbstract ||
                symbol.IsGenericType || symbol.ContainingType != null || symbol.IsFileLocal))
                declarationViolations.Add(new RpcDeclarationViolation(
                    "NetworkContract requires a concrete non-generic top-level AcaciaScript accessible from this assembly.", decl.Identifier.GetLocation()));

            if (networkContract == null && rpcMethods.Count == 0
                && sideMethods.Count == 0
                && !isServerOnly && !isClientOnly
                && sideViolations.Count == 0
                && rpcParamViolations.Count == 0
                && rpcReturnViolations.Count == 0
                && declarationViolations.Count == 0)
            {
                return null;
            }

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = codeQualifiedName.Replace("global::", string.Empty);

            byte[] nameBytes = Encoding.UTF8.GetBytes(fullyQualifiedName);
            ulong scriptTypeId = XxHash64.Hash(nameBytes);

            NetworkSide? sideRestriction = null;
            if (isServerOnly) sideRestriction = NetworkSide.Server;
            else if (isClientOnly) sideRestriction = NetworkSide.Client;

            return new NetworkScriptInfo(
                fullyQualifiedName,
                codeQualifiedName,
                scriptTypeId,
                inheritsAcaciaScript,
                sideRestriction,
                rpcMethods,
                sideMethods,
                rpcReturnViolations,
                sideViolations,
                rpcParamViolations)
            {
                NetworkTypeId = networkContract == null ? null : XxHash64.Hash(Encoding.UTF8.GetBytes(networkContract)),
                Namespace = symbol.ContainingNamespace.IsGlobalNamespace ? string.Empty : symbol.ContainingNamespace.ToDisplayString(),
                ClassName = symbol.Name,
                RpcDeclarationViolations = declarationViolations,
            };
        }

        private static string? FormatRpcTargetValue(TypedConstant value)
        {
            // value is the RpcTarget enum literal -- emit fully qualified to keep
            // generated code namespace-resolution-safe.
            if (value.Kind == TypedConstantKind.Enum && value.Value is int discriminant)
            {
                if (value.Type is INamedTypeSymbol enumType)
                {
                    foreach (ISymbol member in enumType.GetMembers())
                    {
                        if (member is IFieldSymbol f && f.HasConstantValue && f.ConstantValue is int v && v == discriminant)
                        {
                            return enumType.ToDisplayString() + "." + f.Name;
                        }
                    }
                }
            }
            return null;
        }

        private static bool IsEngineAttribute(AttributeData attr, string metadataName)
        {
            INamedTypeSymbol? attributeType = attr.AttributeClass;
            if (attributeType == null) return false;
            return attributeType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                == "global::Acacia.Engine." + metadataName;
        }

        private static bool InheritsFromAcaciaScript(INamedTypeSymbol symbol)
        {
            INamedTypeSymbol? current = symbol.BaseType;
            while (current != null)
            {
                if (current.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    == "global::Acacia.Engine.AcaciaScript")
                {
                    return true;
                }
                current = current.BaseType;
            }
            return false;
        }

        private static bool ImplementsINetMessage(INamedTypeSymbol symbol)
        {
            foreach (INamedTypeSymbol iface in symbol.AllInterfaces)
            {
                if (iface.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                    == "global::Acacia.Engine.Networking.INetMessage")
                {
                    return true;
                }
            }
            return false;
        }

        private static byte GetChannelKindByte(AttributeData attr)
        {
            foreach (KeyValuePair<string, TypedConstant> kv in attr.NamedArguments)
            {
                if (kv.Key == "Channel" && kv.Value.Value != null)
                {
                    return Convert.ToByte(kv.Value.Value);
                }
            }
            return 0;
        }

        // -----------------------------------------------------------------
        // NetworkRegistration.g.cs emitter
        // -----------------------------------------------------------------

        private static string BuildNetworkRegistration(
            List<NetMessageInfo> messages,
            List<NetworkScriptInfo> scripts)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("// Emitted by Acacia.SourceGenerator.NetworkingGenerator.");
            sb.AppendLine("// Do not edit; regenerate by re-building.");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System;");
            sb.AppendLine("using System.Collections.Generic;");
            sb.AppendLine("using System.Runtime.CompilerServices;");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine("using Acacia.Engine.Networking;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine.Generated");
            sb.AppendLine("{");

            // Per-message helper classes ({Type}_Net).
            foreach (NetMessageInfo msg in messages)
            {
                EmitMessageHelper(sb, msg);
                sb.AppendLine();
            }

            // Central registration class.
            sb.AppendLine("    /// <summary>");
            sb.AppendLine("    /// Generated networking-surface registration. Consumed by the sibling");
            sb.AppendLine("    /// Network static API to wire <c>Network.Send&lt;T&gt;</c>, RPC dispatch,");
            sb.AppendLine("    /// and side-restriction enforcement. RegisterAll runs via a module");
            sb.AppendLine("    /// initializer (same pattern as DataRegistration / ScriptRegistration).");
            sb.AppendLine("    /// </summary>");
            sb.AppendLine("    public static class NetworkRegistration");
            sb.AppendLine("    {");
            sb.AppendLine("        private static int _registered;");
            sb.AppendLine();
            EmitFfiDeclarations(sb);
            sb.AppendLine();
            EmitRegistrationTables(sb, messages, scripts);
            sb.AppendLine();
            EmitRegisterAll(sb, messages, scripts);
            sb.AppendLine();
            EmitSendHelpers(sb, messages);
            sb.AppendLine();
            EmitRpcRegistration(sb, scripts);
            sb.AppendLine();
            EmitSideRestrictionHelpers(sb, scripts);
            sb.AppendLine("    }");

            // Module initializer host.
            sb.AppendLine();
            sb.AppendLine("    internal static class NetworkRegistrationInitializer");
            sb.AppendLine("    {");
            sb.AppendLine("        [ModuleInitializer]");
            sb.AppendLine("        internal static void Initialize()");
            sb.AppendLine("        {");
            sb.AppendLine("            NetworkRegistration.RegisterRpcMethods();");
            sb.AppendLine("            if (!global::Acacia.Engine.ScriptRuntime.IsInEditorPluginContext)");
            sb.AppendLine("                NetworkRegistration.RegisterAll();");
            sb.AppendLine("        }");
            sb.AppendLine("    }");

            sb.AppendLine("}");
            EmitScriptRpcBindings(sb, scripts);
            return sb.ToString();
        }

        private static void EmitFfiDeclarations(StringBuilder sb)
        {
            sb.AppendLine("        // Generated send helpers route through Acacia.Engine.Networking.Network so");
            sb.AppendLine("        // the active NetSession backend owns native/web transport choice.");
        }
    }
}
