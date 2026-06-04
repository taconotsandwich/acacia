// Roslyn incremental source generator that discovers the user's networking
// surface and emits NetworkRegistration.g.cs:
//
//   - [NetMessage], [ServerRpc(derive)], [ClientRpc(derive)] structs:
//     generate a {Type}_Net helper with MessageTypeId (xxh3-64 of the path,
//     matching the Rust derive in acacia-net-derive) plus Encode/Decode
//     methods that produce/consume bincode-1.3-compatible bytes.
//
//   - [Replicated] fields on AcaciaScript-derived classes: register the
//     owning script so the engine knows to auto-inject NetworkIdentity, and
//     emit per-field replicate / apply stubs (the actual diffing/wire
//     plumbing is W4c follow-up; the generator emits the metadata table).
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
// matches the convention documented in crates/acacia-net/FFI_CONTRACT.md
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
    [Generator]
    public class NetworkingGenerator : IIncrementalGenerator
    {
        private static readonly DiagnosticDescriptor UnsupportedNetFieldRule = new DiagnosticDescriptor(
            id: "ACACIA101",
            title: "Unsupported [NetMessage] field type",
            messageFormat: "Field '{0}' on '{1}' has type '{2}' which is not supported by the bincode-compatible source generator. Use one of the primitive types (u8..u64, i8..i64, f32, f64, bool, string), an array/List of a supported primitive type, an Option<T> of a supported primitive type, an enum, or a System.Numerics math type (Vector2/3/4, Quaternion).",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor RpcReturnTypeRule = new DiagnosticDescriptor(
            id: "ACACIA102",
            title: "[ServerRpc] / [ClientRpc] methods must return void",
            messageFormat: "Method '{0}' on '{1}' is marked '{2}' but returns '{3}' instead of void; networking RPCs must return void",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor SideAttributeOnNonScriptRule = new DiagnosticDescriptor(
            id: "ACACIA103",
            title: "[ServerOnly] / [ClientOnly] requires AcaciaScript",
            messageFormat: "Class '{0}' is marked '{1}' but does not derive from AcaciaScript. Side-restriction attributes only apply to script classes.",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Warning,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor UnsupportedRpcParamRule = new DiagnosticDescriptor(
            id: "ACACIA104",
            title: "Unsupported [ServerRpc] / [ClientRpc] parameter type",
            messageFormat: "Parameter '{0}' on RPC '{1}.{2}' has type '{3}' which is not supported by the bincode-compatible source generator. Use a primitive (u8..u64, i8..i64, f32, f64, bool, string), an enum, an array/List of a supported primitive type, an Option<T>, or a System.Numerics math type (Vector2/3/4, Quaternion).",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor NetMessageTargetRule = new DiagnosticDescriptor(
            id: "ACACIA105",
            title: "[NetMessage] payloads must be structs",
            messageFormat: "Type '{0}' is marked [NetMessage] but is not a struct",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor NetMessageInterfaceRule = new DiagnosticDescriptor(
            id: "ACACIA106",
            title: "[NetMessage] structs must implement INetMessage",
            messageFormat: "Type '{0}' is marked [NetMessage] but does not implement Acacia.Engine.INetMessage",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            // Collect [NetMessage] / [ServerRpc] / [ClientRpc] struct types.
            IncrementalValuesProvider<NetMessageInfo?> messageProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) =>
                        node is StructDeclarationSyntax || node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNetMessageInfo(ctx))
                .Where(static info => info != null);

            // Collect [Replicated]-field / RPC-method / side-restricted script classes.
            IncrementalValuesProvider<NetworkScriptInfo?> scriptProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNetworkScriptInfo(ctx))
                .Where(static info => info != null);

            IncrementalValueProvider<(ImmutableArray<NetMessageInfo?>, ImmutableArray<NetworkScriptInfo?>)> combined =
                messageProvider.Collect().Combine(scriptProvider.Collect());

            context.RegisterSourceOutput(combined, static (spc, items) =>
            {
                List<NetMessageInfo> messages = new List<NetMessageInfo>();
                foreach (NetMessageInfo? item in items.Item1)
                {
                    if (item != null) messages.Add(item);
                }
                List<NetworkScriptInfo> scripts = new List<NetworkScriptInfo>();
                foreach (NetworkScriptInfo? item in items.Item2)
                {
                    if (item != null) scripts.Add(item);
                }

                // Report any per-message field violations.
                foreach (NetMessageInfo message in messages)
                {
                    if (message.Kind == NetMessageKind.Message && !message.IsStruct)
                    {
                        spc.ReportDiagnostic(Diagnostic.Create(
                            NetMessageTargetRule, message.DeclarationLocation,
                            message.FullyQualifiedName));
                    }
                    if (message.Kind == NetMessageKind.Message
                        && message.IsStruct
                        && !message.ImplementsINetMessage)
                    {
                        spc.ReportDiagnostic(Diagnostic.Create(
                            NetMessageInterfaceRule, message.DeclarationLocation,
                            message.FullyQualifiedName));
                    }
                    foreach (NetFieldViolation v in message.FieldViolations)
                    {
                        spc.ReportDiagnostic(Diagnostic.Create(
                            UnsupportedNetFieldRule, v.Location,
                            v.FieldName, message.FullyQualifiedName, v.TypeDisplay));
                    }
                }

                foreach (NetworkScriptInfo script in scripts)
                {
                    foreach (RpcMethodViolation v in script.RpcReturnViolations)
                    {
                        spc.ReportDiagnostic(Diagnostic.Create(
                            RpcReturnTypeRule, v.Location,
                            v.MethodName, script.FullyQualifiedName, v.AttributeName, v.ReturnType));
                    }
                    foreach (SideAttributeViolation v in script.SideAttributeViolations)
                    {
                        spc.ReportDiagnostic(Diagnostic.Create(
                            SideAttributeOnNonScriptRule, v.Location,
                            script.FullyQualifiedName, v.AttributeName));
                    }
                    // W8.5 A3: unsupported RPC parameter type -> ACACIA104.
                    foreach (RpcParamViolation v in script.RpcParamViolations)
                    {
                        spc.ReportDiagnostic(Diagnostic.Create(
                            UnsupportedRpcParamRule, v.Location,
                            v.ParamName, script.FullyQualifiedName, v.MethodName, v.TypeDisplay));
                    }
                }

                // W8.5 fix A11: only emit `NetworkRegistration.g.cs` when the
                // consuming assembly actually declares networking surface. Without
                // this gate the generator emitted the same `NetworkRegistration`
                // class into *every* consumer (including ones that already
                // referenced `Acacia.Engine`), producing CS0436 type-conflict
                // warnings at every assembly boundary.
                List<NetMessageInfo> validMessages = new List<NetMessageInfo>();
                foreach (NetMessageInfo message in messages)
                {
                    if (message.Kind == NetMessageKind.Message
                        && (!message.IsStruct || !message.ImplementsINetMessage))
                    {
                        continue;
                    }
                    validMessages.Add(message);
                }

                if (validMessages.Count == 0 && scripts.Count == 0)
                {
                    return;
                }
                spc.AddSource(
                    "NetworkRegistration.g.cs",
                    SourceText.From(BuildNetworkRegistration(validMessages, scripts), Encoding.UTF8));
            });
        }

        // -----------------------------------------------------------------
        // [NetMessage] / [ServerRpc] / [ClientRpc] type discovery
        // -----------------------------------------------------------------

        private static NetMessageInfo? GetNetMessageInfo(GeneratorSyntaxContext ctx)
        {
            TypeDeclarationSyntax decl = (TypeDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(decl) is not INamedTypeSymbol symbol)
                return null;
            if (symbol.IsAbstract)
                return null;

            NetMessageKind? kind = null;
            byte defaultChannel = 0;
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (IsEngineAttribute(attr, "NetMessageAttribute"))
                {
                    kind = NetMessageKind.Message;
                    defaultChannel = GetChannelKindByte(attr);
                    break;
                }
                if (IsEngineAttribute(attr, "ServerRpcAttribute"))
                {
                    // ServerRpc-as-derive on a struct (parallels Rust's derive).
                    if (decl is StructDeclarationSyntax) { kind = NetMessageKind.ServerRpcType; break; }
                }
                if (IsEngineAttribute(attr, "ClientRpcAttribute"))
                {
                    if (decl is StructDeclarationSyntax) { kind = NetMessageKind.ClientRpcType; break; }
                }
            }
            if (kind == null)
                return null;

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = codeQualifiedName.Replace("global::", string.Empty);

            // Compute MessageTypeId = xxh3_64("{Namespace}::{TypeName}") per FFI_CONTRACT.md.
            string namespacePath = symbol.ContainingNamespace.IsGlobalNamespace
                ? string.Empty
                : symbol.ContainingNamespace.ToDisplayString();
            string pathInput = namespacePath.Length > 0
                ? namespacePath + "::" + symbol.Name
                : symbol.Name;
            ulong messageTypeId = XxHash3.HashUtf8(pathInput);

            // Collect fields in declaration order (the bincode wire layout is
            // field-order concatenation with no length prefix for structs).
            List<NetFieldInfo> fields = new List<NetFieldInfo>();
            List<NetFieldViolation> violations = new List<NetFieldViolation>();
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IFieldSymbol field) continue;
                if (field.IsStatic || field.IsConst) continue;
                if (field.AssociatedSymbol is IPropertySymbol)
                {
                    // Backing field for a property: skip the synthetic field
                    // and let the property path drive (handled below).
                    continue;
                }

                NetFieldInfo? info = ClassifyNetField(field.Name, field.Type, field.Locations.FirstOrDefault());
                if (info == null)
                {
                    Location? loc = field.Locations.Length > 0 ? field.Locations[0] : decl.Identifier.GetLocation();
                    violations.Add(new NetFieldViolation(field.Name, DisplayType(field.Type), loc));
                }
                else
                {
                    fields.Add(info);
                }
            }
            // Also collect public auto-properties so user can write `public string Text { get; set; }`
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IPropertySymbol prop) continue;
                if (prop.IsStatic || prop.IsIndexer) continue;
                if (prop.DeclaredAccessibility != Accessibility.Public) continue;
                if (prop.SetMethod == null) continue;

                NetFieldInfo? info = ClassifyNetField(prop.Name, prop.Type, prop.Locations.FirstOrDefault());
                if (info == null)
                {
                    Location? loc = prop.Locations.Length > 0 ? prop.Locations[0] : decl.Identifier.GetLocation();
                    violations.Add(new NetFieldViolation(prop.Name, DisplayType(prop.Type), loc));
                }
                else
                {
                    fields.Add(new NetFieldInfo(info.Name, info.Kind, info.ElementKind, true, info.ElementCodeType, info.CodeType, info.EnumUnderlying));
                }
            }

            bool isStruct = decl is StructDeclarationSyntax;
            bool implementsINetMessage = ImplementsINetMessage(symbol);
            return new NetMessageInfo(
                fullyQualifiedName,
                codeQualifiedName,
                symbol.Name,
                pathInput,
                messageTypeId,
                kind.Value,
                isStruct,
                implementsINetMessage,
                defaultChannel,
                fields,
                violations,
                decl.Identifier.GetLocation());
        }

        private static NetFieldInfo? ClassifyNetField(string name, ITypeSymbol type, Location? loc)
        {
            string code = DisplayType(type);
            NetFieldKind? simple = ClassifySimple(type);
            if (simple != null)
            {
                return new NetFieldInfo(name, simple.Value, null, false, null, code, null);
            }

            // W8.5 A3: System.Numerics math types -> field-by-field f32 encode.
            NetFieldKind? mathKind = ClassifyMathStruct(type);
            if (mathKind != null)
            {
                return new NetFieldInfo(name, mathKind.Value, null, false, null, code, null);
            }

            if (type.TypeKind == TypeKind.Enum && type is INamedTypeSymbol enumType)
            {
                INamedTypeSymbol? underlying = enumType.EnumUnderlyingType;
                if (underlying == null) return null;
                string underlyingName = underlying.SpecialType switch
                {
                    SpecialType.System_Byte => "u8",
                    SpecialType.System_SByte => "i8",
                    SpecialType.System_UInt16 => "u16",
                    SpecialType.System_Int16 => "i16",
                    SpecialType.System_UInt32 => "u32",
                    SpecialType.System_Int32 => "i32",
                    SpecialType.System_UInt64 => "u64",
                    SpecialType.System_Int64 => "i64",
                    _ => string.Empty,
                };
                if (underlyingName.Length == 0) return null;
                return new NetFieldInfo(name, NetFieldKind.Enum, null, false, null, code, underlyingName);
            }

            // T[]
            if (type is IArrayTypeSymbol arr && arr.Rank == 1)
            {
                NetFieldKind? elemKind = ClassifySimple(arr.ElementType);
                if (elemKind == null) return null;
                string elemCode = DisplayType(arr.ElementType);
                return new NetFieldInfo(name, NetFieldKind.Array, elemKind, false, elemCode, code, null);
            }

            // List<T>
            if (type is INamedTypeSymbol named && named.IsGenericType
                && named.ConstructedFrom.ToDisplayString() == "System.Collections.Generic.List<T>"
                && named.TypeArguments.Length == 1)
            {
                NetFieldKind? elemKind = ClassifySimple(named.TypeArguments[0]);
                if (elemKind == null) return null;
                string elemCode = DisplayType(named.TypeArguments[0]);
                return new NetFieldInfo(name, NetFieldKind.List, elemKind, false, elemCode, code, null);
            }

            // Option<T> -> T? for nullable value types only (Nullable<T>).
            if (type is INamedTypeSymbol named2 && named2.IsGenericType
                && named2.ConstructedFrom.SpecialType == SpecialType.System_Nullable_T
                && named2.TypeArguments.Length == 1)
            {
                NetFieldKind? innerKind = ClassifySimple(named2.TypeArguments[0]);
                if (innerKind == null) return null;
                string innerCode = DisplayType(named2.TypeArguments[0]);
                return new NetFieldInfo(name, NetFieldKind.OptionValue, innerKind, false, innerCode, code, null);
            }

            return null;
        }

        /// <summary>
        /// W8.5 A3: classify a `System.Numerics.Vector2/3/4` or
        /// `System.Numerics.Quaternion` so [NetMessage] fields and RPC
        /// parameters can use them. The wire format is N sequential f32s
        /// (X, then Y, then Z, then W as applicable) matching the Rust
        /// side's `bincode::serde::encode(&glam::Vec3)`.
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
        // [Replicated] field / RPC method / side-restricted class discovery
        // -----------------------------------------------------------------

        private static NetworkScriptInfo? GetNetworkScriptInfo(GeneratorSyntaxContext ctx)
        {
            ClassDeclarationSyntax decl = (ClassDeclarationSyntax)ctx.Node;
            if (ctx.SemanticModel.GetDeclaredSymbol(decl) is not INamedTypeSymbol symbol)
                return null;
            if (symbol.IsAbstract)
                return null;

            // Collect attributes that we care about.
            bool isServerOnly = false;
            bool isClientOnly = false;
            foreach (AttributeData attr in symbol.GetAttributes())
            {
                if (IsEngineAttribute(attr, "ServerOnlyAttribute")) isServerOnly = true;
                if (IsEngineAttribute(attr, "ClientOnlyAttribute")) isClientOnly = true;
            }

            // Collect [Replicated] fields (any access modifier; field declared on this type only).
            List<ReplicatedFieldInfo> replicatedFields = new List<ReplicatedFieldInfo>();
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IFieldSymbol field) continue;
                if (field.IsStatic || field.IsConst) continue;
                bool isReplicated = false;
                bool predict = false;
                foreach (AttributeData attr in field.GetAttributes())
                {
                    if (IsEngineAttribute(attr, "ReplicatedAttribute"))
                    {
                        isReplicated = true;
                        // Parse named argument `predict: true`.
                        foreach (KeyValuePair<string, TypedConstant> kv in attr.NamedArguments)
                        {
                            if (kv.Key == "predict" && kv.Value.Value is bool b)
                                predict = b;
                        }
                        // Or positional arg.
                        if (attr.ConstructorArguments.Length == 1 && attr.ConstructorArguments[0].Value is bool bp)
                            predict = bp;
                    }
                }
                if (isReplicated)
                {
                    replicatedFields.Add(new ReplicatedFieldInfo(
                        field.Name,
                        DisplayType(field.Type),
                        predict));
                }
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
                if (method.IsStatic) continue;

                bool isServerRpc = false;
                bool isClientRpc = false;
                string? rpcTargetExpr = null;
                bool isServer = false;
                bool isClient = false;

                foreach (AttributeData attr in method.GetAttributes())
                {
                    if (IsEngineAttribute(attr, "ServerRpcAttribute")) { isServerRpc = true; }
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
                    foreach (IParameterSymbol p in method.Parameters)
                    {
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
                    ulong dispatchId = XxHash3.HashUtf8(rpcPath);

                    rpcMethods.Add(new RpcMethodInfo(
                        method.Name,
                        isServerRpc ? RpcDirection.ServerRpc : RpcDirection.ClientRpc,
                        rpcTargetExpr,
                        parameters,
                        rpcPath,
                        dispatchId));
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

            if (replicatedFields.Count == 0
                && rpcMethods.Count == 0
                && sideMethods.Count == 0
                && !isServerOnly && !isClientOnly
                && sideViolations.Count == 0
                && rpcParamViolations.Count == 0
                && rpcReturnViolations.Count == 0)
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
                replicatedFields,
                rpcMethods,
                sideMethods,
                rpcReturnViolations,
                sideViolations,
                rpcParamViolations);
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
                    == "global::Acacia.Engine.INetMessage")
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
            sb.AppendLine("using System.Runtime.InteropServices;");
            sb.AppendLine("using Acacia.Engine;");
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
            EmitRpcDispatchers(sb, scripts);
            sb.AppendLine();
            EmitSideRestrictionHelpers(sb, scripts);
            sb.AppendLine();
            EmitReplicatedRegistry(sb, scripts);
            sb.AppendLine("    }");

            // Module initializer host.
            sb.AppendLine();
            sb.AppendLine("    internal static class NetworkRegistrationInitializer");
            sb.AppendLine("    {");
            sb.AppendLine("        [ModuleInitializer]");
            sb.AppendLine("        internal static void Initialize() => NetworkRegistration.RegisterAll();");
            sb.AppendLine("    }");

            sb.AppendLine("}");
            return sb.ToString();
        }

        private static void EmitFfiDeclarations(StringBuilder sb)
        {
            sb.AppendLine("        // -------- FFI signatures (mirror acacia-net/FFI_CONTRACT.md) --------");
            // W7: net symbols live in `libacacia_net.so` (the cdylib produced by
            // `acacia-net` when its `ffi` feature is on), not in the runtime
            // aggregate `acacia_ffi`. The resolver falls back to the main-program
            // handle so production-runtime hosts still resolve.
            sb.AppendLine("        private const string NetLibName = \"acacia_net\";");
            sb.AppendLine();
            sb.AppendLine("        [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]");
            sb.AppendLine("        private static extern uint acacia_net_register_send(ulong type_id, byte channel);");
            sb.AppendLine();
            sb.AppendLine("        [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]");
            sb.AppendLine("        private static extern uint acacia_net_register_recv(ulong type_id, byte channel);");
            sb.AppendLine();
            sb.AppendLine("        [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]");
            sb.AppendLine("        private static extern unsafe uint acacia_net_send_bytes(");
            sb.AppendLine("            ulong conn, ulong type_id, byte channel, byte* bytes_ptr, int bytes_len);");
            sb.AppendLine();
            sb.AppendLine("        [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]");
            sb.AppendLine("        private static extern unsafe uint acacia_net_broadcast_bytes(");
            sb.AppendLine("            ulong type_id, byte channel, byte* bytes_ptr, int bytes_len);");
            sb.AppendLine();
            sb.AppendLine("        [DllImport(NetLibName, CallingConvention = CallingConvention.Cdecl)]");
            sb.AppendLine("        private static extern unsafe uint acacia_net_rpc_send(");
            sb.AppendLine("            ulong type_id, byte target_kind, ulong target_conn,");
            sb.AppendLine("            byte* bytes_ptr, int bytes_len);");
        }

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
            sb.AppendLine("        public readonly struct ReplicatedFieldEntry");
            sb.AppendLine("        {");
            sb.AppendLine("            public readonly string ScriptFullName;");
            sb.AppendLine("            public readonly string FieldName;");
            sb.AppendLine("            public readonly string FieldType;");
            sb.AppendLine("            public readonly bool Predict;");
            sb.AppendLine("            public ReplicatedFieldEntry(string s, string f, string t, bool p)");
            sb.AppendLine("            { ScriptFullName = s; FieldName = f; FieldType = t; Predict = p; }");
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
            sb.AppendLine("        public static readonly ReplicatedFieldEntry[] ReplicatedFields = new ReplicatedFieldEntry[]");
            sb.AppendLine("        {");
            foreach (NetworkScriptInfo s in scripts)
            {
                foreach (ReplicatedFieldInfo f in s.ReplicatedFields)
                {
                    string predict = f.Predict ? "true" : "false";
                    sb.AppendLine($"            new ReplicatedFieldEntry(\"{Escape(s.FullyQualifiedName)}\", \"{Escape(f.FieldName)}\", \"{Escape(f.FieldType)}\", {predict}),");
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
            sb.AppendLine("        /// <summary>Script type ids of [Replicated]-bearing scripts. Network identity is auto-injected.</summary>");
            sb.AppendLine("        public static readonly ulong[] NetworkIdentityRequiredScriptIds = new ulong[]");
            sb.AppendLine("        {");
            HashSet<string> identityEmitted = new HashSet<string>();
            foreach (NetworkScriptInfo s in scripts)
            {
                if (s.ReplicatedFields.Count == 0) continue;
                if (!identityEmitted.Add(s.FullyQualifiedName)) continue;
                sb.AppendLine($"            0x{s.ScriptTypeId:X16}UL, // {s.FullyQualifiedName}");
            }
            sb.AppendLine("        };");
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
                sb.AppendLine($"            global::Acacia.Engine.NetTypeRegistry.Register<{m.CodeQualifiedName}>(");
                sb.AppendLine($"                global::Acacia.Engine.Generated.{helperName}.MessageTypeId,");
                sb.AppendLine($"                (global::Acacia.Engine.ChannelKind){m.DefaultChannel},");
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
            sb.AppendLine("            // The native side ignores the registration calls until the NetPlugin");
            sb.AppendLine("            // is installed; the calls become a no-op there until then. Either");
            sb.AppendLine("            // outcome (success or net_status::NetMissing) is acceptable at this");
            sb.AppendLine("            // bootstrap point. Note: NetTypeRegistry.Register above already calls");
            sb.AppendLine("            // acacia_net_register_send for each [NetMessage]; this loop ensures");
            sb.AppendLine("            // the receive side is materialized for RPC marker types too.");
            sb.AppendLine("            //");
            sb.AppendLine("            // W8.5 A1: swallow the loader exceptions when the native cdylib");
            sb.AppendLine("            // is not available (typical for `dotnet test` hosts; the engine");
            sb.AppendLine("            // runtime loads it).");
            sb.AppendLine("            try");
            sb.AppendLine("            {");
            sb.AppendLine("                foreach (MessageEntry m in Messages)");
            sb.AppendLine("                {");
            sb.AppendLine("                    _ = acacia_net_register_send(m.TypeId, m.DefaultChannel);");
            sb.AppendLine("                    _ = acacia_net_register_recv(m.TypeId, m.DefaultChannel);");
            sb.AppendLine("                }");
            sb.AppendLine("            }");
            sb.AppendLine("            catch (global::System.DllNotFoundException) { }");
            sb.AppendLine("            catch (global::System.EntryPointNotFoundException) { }");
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
                sb.AppendLine($"        public static unsafe uint Send(ulong connection, in {m.CodeQualifiedName} message, byte channel = {m.DefaultChannel})");
                sb.AppendLine("        {");
                sb.AppendLine($"            byte[] bytes = global::Acacia.Engine.Generated.{helperName}.Encode(in message);");
                sb.AppendLine("            fixed (byte* p = bytes)");
                sb.AppendLine("            {");
                sb.AppendLine($"                return acacia_net_send_bytes(connection, global::Acacia.Engine.Generated.{helperName}.MessageTypeId, channel, p, bytes.Length);");
                sb.AppendLine("            }");
                sb.AppendLine("        }");
                sb.AppendLine();
                sb.AppendLine($"        /// <summary>Broadcast <see cref=\"{m.FullyQualifiedName}\"/> to all peers.</summary>");
                sb.AppendLine($"        public static unsafe uint Broadcast(in {m.CodeQualifiedName} message, byte channel = {m.DefaultChannel})");
                sb.AppendLine("        {");
                sb.AppendLine($"            byte[] bytes = global::Acacia.Engine.Generated.{helperName}.Encode(in message);");
                sb.AppendLine("            fixed (byte* p = bytes)");
                sb.AppendLine("            {");
                sb.AppendLine($"                return acacia_net_broadcast_bytes(global::Acacia.Engine.Generated.{helperName}.MessageTypeId, channel, p, bytes.Length);");
                sb.AppendLine("            }");
                sb.AppendLine("        }");
                sb.AppendLine();
            }
        }

        private static void EmitRpcDispatchers(StringBuilder sb, List<NetworkScriptInfo> scripts)
        {
            sb.AppendLine("        // -------- per-RPC dispatchers --------");
            sb.AppendLine("        // Each [ServerRpc] / [ClientRpc] method produces an internal helper that");
            sb.AppendLine("        // bincode-encodes its parameters and forwards the bytes through the");
            sb.AppendLine("        // acacia_net_rpc_send FFI stub. The public RpcTarget enum is not");
            sb.AppendLine("        // the FFI discriminant: the ABI accepts Single=0, All=1 and");
            sb.AppendLine("        // rejects Owner/Others unless the managed call site resolves them.");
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
                    sb.AppendLine($"        public static unsafe uint {fnName}({paramSig}{commaIfArgs}{targetParam})");
                    sb.AppendLine("        {");
                    sb.AppendLine("            BincodeWriter w = new BincodeWriter(64);");
                    foreach (RpcParameterInfo p in r.Parameters)
                    {
                        sb.AppendLine("            " + EmitEncodeStatement("w", p.Name, p.Classification, indent: ""));
                    }
                    sb.AppendLine("            byte[] bytes = w.ToArray();");
                    if (r.Direction == RpcDirection.ClientRpc)
                    {
                        sb.AppendLine("            byte ffiTargetKind = ToFfiClientRpcTarget(targetKind, targetConn);");
                    }
                    sb.AppendLine("            fixed (byte* p = bytes)");
                    sb.AppendLine("            {");
                    if (r.Direction == RpcDirection.ClientRpc)
                    {
                        sb.AppendLine($"                return acacia_net_rpc_send(0x{r.DispatchId:X16}UL, ffiTargetKind, targetConn, p, bytes.Length);");
                    }
                    else
                    {
                        sb.AppendLine($"                return acacia_net_rpc_send(0x{r.DispatchId:X16}UL, /*Server=*/0, serverConn, p, bytes.Length);");
                    }
                    sb.AppendLine("            }");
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
            sb.AppendLine("                3 => throw new global::System.ArgumentException(\"RpcTarget.Single requires a non-zero targetConn.\", nameof(targetConn)),");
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

        private static void EmitReplicatedRegistry(StringBuilder sb, List<NetworkScriptInfo> scripts)
        {
            sb.AppendLine("        /// <summary>");
            sb.AppendLine("        /// Returns the script type ids that should auto-inject NetworkIdentity.");
            sb.AppendLine("        /// Equivalent to the source generator having emitted");
            sb.AppendLine("        /// <c>[RequireComponent(typeof(NetworkIdentity))]</c> on each one.");
            sb.AppendLine("        /// </summary>");
            sb.AppendLine("        public static ReadOnlySpan<ulong> ScriptsRequiringNetworkIdentity =>");
            sb.AppendLine("            NetworkIdentityRequiredScriptIds;");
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
            sb.AppendLine("            BincodeWriter w = new BincodeWriter(64);");
            foreach (NetFieldInfo f in m.Fields)
            {
                sb.AppendLine("            " + EmitEncodeStatement("w", "message." + f.Name, f, indent: ""));
            }
            sb.AppendLine("            return w.ToArray();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine($"        public static {m.CodeQualifiedName} Decode(ReadOnlySpan<byte> bytes)");
            sb.AppendLine("        {");
            sb.AppendLine("            BincodeReader r = new BincodeReader(bytes);");
            sb.AppendLine($"            {m.CodeQualifiedName} result = default!;");
            foreach (NetFieldInfo f in m.Fields)
            {
                sb.AppendLine("            " + EmitDecodeStatement("r", "result." + f.Name, f, indent: ""));
            }
            sb.AppendLine("            if (!r.IsExhausted)");
            sb.AppendLine($"                throw new global::System.InvalidOperationException(\"BincodeReader: trailing bytes after {Escape(m.FullyQualifiedName)}.\");");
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
            // Wire layout matches the Rust side's bincode-1.3 sequential
            // f32 encoding for `glam::Vec2/3/4 / Quat`.
            Vector2, Vector3, Vector4, Quaternion,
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
            public ulong ScriptTypeId { get; }
            public bool InheritsAcaciaScript { get; }
            public NetworkSide? SideRestriction { get; }
            public List<ReplicatedFieldInfo> ReplicatedFields { get; }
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
                List<ReplicatedFieldInfo> replicatedFields,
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
                ReplicatedFields = replicatedFields;
                RpcMethods = rpcMethods;
                SideMethods = sideMethods;
                RpcReturnViolations = rpcReturnViolations;
                SideAttributeViolations = sideAttributeViolations;
                RpcParamViolations = rpcParamViolations;
            }
        }

        private sealed class ReplicatedFieldInfo
        {
            public string FieldName { get; }
            public string FieldType { get; }
            public bool Predict { get; }

            public ReplicatedFieldInfo(string fieldName, string fieldType, bool predict)
            {
                FieldName = fieldName;
                FieldType = fieldType;
                Predict = predict;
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
        }

        private sealed class RpcParameterInfo
        {
            public string Name { get; }
            public string CodeType { get; }
            public NetFieldInfo Classification { get; }

            public RpcParameterInfo(string name, string codeType, NetFieldInfo classification)
            {
                Name = name;
                CodeType = codeType;
                Classification = classification;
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
