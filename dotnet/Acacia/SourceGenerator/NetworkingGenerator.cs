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
    public partial class NetworkingGenerator : IIncrementalGenerator
    {
        private static readonly DiagnosticDescriptor UnsupportedNetFieldRule = new DiagnosticDescriptor(
            id: "ACACIA101",
            title: "Unsupported [NetMessage] field type",
            messageFormat: "Field '{0}' on '{1}' has type '{2}' which is not supported by the postcard-compatible source generator. Use one of the primitive types (u8..u64, i8..i64, f32, f64, bool, string), an array/List of a supported primitive type, an Option<T> of a supported primitive type, an enum, or a System.Numerics math type (Vector2/3/4, Quaternion).",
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
            messageFormat: "Parameter '{0}' on RPC '{1}.{2}' has type '{3}' which is not supported by the postcard-compatible source generator. Use a primitive (u8..u64, i8..i64, f32, f64, bool, string), an enum, an array/List of a supported primitive type, an Option<T>, a System.Numerics math type (Vector2/3/4, Quaternion), or a FixedStep frame generated from this project's input assets.",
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
            messageFormat: "Type '{0}' is marked [NetMessage] but does not implement Acacia.Engine.Networking.INetMessage",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true);

        private static readonly DiagnosticDescriptor RpcDeclarationRule = new DiagnosticDescriptor(
            id: "ACACIA107",
            title: "Invalid script RPC declaration",
            messageFormat: "{0}",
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

            // Collect RPC-method / side-restricted script classes.
            IncrementalValuesProvider<NetworkScriptInfo?> scriptProvider =
                context.SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNetworkScriptInfo(ctx))
                .Where(static info => info != null);

            IncrementalValueProvider<(ImmutableArray<NetMessageInfo?>, ImmutableArray<NetworkScriptInfo?>)> combined =
                messageProvider.Collect().Combine(scriptProvider.Collect());

            // The input frames, and the compilation to bind frame parameters in.
            IncrementalValueProvider<(List<InputFrameType> Left, Compilation Right)> frames =
                InputFrameTypes(context).Combine(context.CompilationProvider);

            context.RegisterSourceOutput(combined.Combine(frames), static (spc, input) =>
            {
                var items = input.Left;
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
                scripts = ResolveInputFrames(scripts, input.Right.Left, input.Right.Right);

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
                    foreach (RpcDeclarationViolation v in script.RpcDeclarationViolations)
                        spc.ReportDiagnostic(Diagnostic.Create(RpcDeclarationRule, v.Location, v.Reason));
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

            // Compute MessageTypeId = xxh3_64("{Namespace}::{TypeName}") per
            // crates/acacia-net/src/ffi.rs.
            string namespacePath = symbol.ContainingNamespace.IsGlobalNamespace
                ? string.Empty
                : symbol.ContainingNamespace.ToDisplayString();
            string pathInput = namespacePath.Length > 0
                ? namespacePath + "::" + symbol.Name
                : symbol.Name;
            ulong messageTypeId = XxHash3.HashUtf8(pathInput);

            // Collect fields in declaration order (the postcard wire layout is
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
    }
}
