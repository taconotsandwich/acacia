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
        private static readonly DiagnosticDescriptor RpcReturnTypeRule = new DiagnosticDescriptor(
            id: "ACACIA102",
            title: "[ServerRpc] / [ClientRpc] methods must return void",
            messageFormat: "Method '{0}' on '{1}' is marked '{2}' but returns '{3}' instead of void; networking RPCs "
                + "must return void",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        private static readonly DiagnosticDescriptor SideAttributeOnNonScriptRule = new DiagnosticDescriptor(
            id: "ACACIA103",
            title: "[ServerOnly] / [ClientOnly] requires AcaciaScript",
            messageFormat: "Class '{0}' is marked '{1}' but does not derive from AcaciaScript. Side-restriction "
                + "attributes only apply to script classes.",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Warning,
            isEnabledByDefault: true
        );

        private static readonly DiagnosticDescriptor NetMessageTargetRule = new DiagnosticDescriptor(
            id: "ACACIA105",
            title: "[NetMessage] payloads must be structs",
            messageFormat: "Type '{0}' is marked [NetMessage] but is not a struct",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        private static readonly DiagnosticDescriptor NetMessageInterfaceRule = new DiagnosticDescriptor(
            id: "ACACIA106",
            title: "[NetMessage] structs must implement INetMessage",
            messageFormat: "Type '{0}' is marked [NetMessage] but does not implement Acacia.Engine.Networking."
                + "INetMessage",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        private static readonly DiagnosticDescriptor RpcDeclarationRule = new DiagnosticDescriptor(
            id: "ACACIA107",
            title: "Invalid script RPC declaration",
            messageFormat: "{0}",
            category: "Acacia.Networking",
            defaultSeverity: DiagnosticSeverity.Error,
            isEnabledByDefault: true
        );

        internal static bool HasPostcardCodec(Compilation compilation) =>
            compilation.GetTypeByMetadataName("Acacia.Engine.Networking.PostcardWriter")?.ContainingAssembly.Name
                == "Acacia.Engine"
            && compilation.GetTypeByMetadataName("Acacia.Engine.Networking.PostcardReader")?.ContainingAssembly.Name
                == "Acacia.Engine";

        public void Initialize(IncrementalGeneratorInitializationContext context)
        {
            // Collect [NetMessage] / [ServerRpc] / [ClientRpc] struct types.
            IncrementalValuesProvider<NetMessageInfo?> messageProvider = context
                .SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is StructDeclarationSyntax || node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNetMessageInfo(ctx)
                )
                .Where(static info => info != null);

            // Collect RPC-method / side-restricted script classes.
            IncrementalValuesProvider<NetworkScriptInfo?> scriptProvider = context
                .SyntaxProvider.CreateSyntaxProvider(
                    predicate: static (node, _) => node is ClassDeclarationSyntax,
                    transform: static (ctx, _) => GetNetworkScriptInfo(ctx)
                )
                .Where(static info => info != null);

            IncrementalValueProvider<(ImmutableArray<NetMessageInfo?>, ImmutableArray<NetworkScriptInfo?>)> combined =
                messageProvider.Collect().Combine(scriptProvider.Collect());

            // The input frames, and the compilation to bind frame parameters in.
            IncrementalValueProvider<(List<InputFrameType> Left, Compilation Right)> frames = InputFrameTypes(context)
                .Combine(context.CompilationProvider);

            context.RegisterSourceOutput(combined.Combine(frames), static (spc, input) =>
            {
                if (!HasPostcardCodec(input.Right.Right))
                    return;

                var items = input.Left;
                List<NetMessageInfo> messages = new List<NetMessageInfo>();
                foreach (NetMessageInfo? item in items.Item1)
                {
                    if (item != null)
                        messages.Add(item);
                }
                List<NetworkScriptInfo> scripts = new List<NetworkScriptInfo>();
                foreach (NetworkScriptInfo? item in items.Item2)
                {
                    if (item != null)
                        scripts.Add(item);
                }
                scripts = ResolveInputFrames(scripts, input.Right.Left, input.Right.Right);

                // Report any per-message field violations.
                foreach (NetMessageInfo message in messages)
                {
                    if (message.Kind == NetMessageKind.Message && !message.IsStruct)
                    {
                        spc.ReportDiagnostic(
                            Diagnostic.Create(
                                NetMessageTargetRule,
                                message.DeclarationLocation,
                                message.FullyQualifiedName
                            )
                        );
                    }
                    if (message.Kind == NetMessageKind.Message && message.IsStruct && !message.ImplementsINetMessage)
                    {
                        spc.ReportDiagnostic(
                            Diagnostic.Create(
                                NetMessageInterfaceRule,
                                message.DeclarationLocation,
                                message.FullyQualifiedName
                            )
                        );
                    }
                    foreach (NetFieldViolation v in message.FieldViolations)
                    {
                        spc.ReportDiagnostic(
                            Diagnostic.Create(
                                SerializationDiagnostics.UnsupportedFieldRule,
                                v.Location,
                                $"Field '{v.FieldName}'",
                                message.FullyQualifiedName,
                                v.TypeDisplay,
                                "a network message",
                                v.Reason
                            )
                        );
                    }
                }

                foreach (NetworkScriptInfo script in scripts)
                {
                    foreach (RpcDeclarationViolation v in script.RpcDeclarationViolations)
                        spc.ReportDiagnostic(Diagnostic.Create(RpcDeclarationRule, v.Location, v.Reason));
                    foreach (RpcMethodViolation v in script.RpcReturnViolations)
                    {
                        spc.ReportDiagnostic(
                            Diagnostic.Create(
                                RpcReturnTypeRule,
                                v.Location,
                                v.MethodName,
                                script.FullyQualifiedName,
                                v.AttributeName,
                                v.ReturnType
                            )
                        );
                    }
                    foreach (SideAttributeViolation v in script.SideAttributeViolations)
                    {
                        spc.ReportDiagnostic(
                            Diagnostic.Create(
                                SideAttributeOnNonScriptRule,
                                v.Location,
                                script.FullyQualifiedName,
                                v.AttributeName
                            )
                        );
                    }
                    foreach (RpcParamViolation v in script.RpcParamViolations)
                    {
                        spc.ReportDiagnostic(
                            Diagnostic.Create(
                                SerializationDiagnostics.UnsupportedFieldRule,
                                v.Location,
                                $"Parameter '{v.ParamName}'",
                                script.FullyQualifiedName + "." + v.MethodName,
                                v.TypeDisplay,
                                "an RPC",
                                v.Reason
                            )
                        );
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
                    if (message.Kind == NetMessageKind.Message && (!message.IsStruct || !message.ImplementsINetMessage))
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
                    SourceText.From(BuildNetworkRegistration(validMessages, scripts), Encoding.UTF8)
                );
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
                    if (decl is StructDeclarationSyntax)
                    {
                        kind = NetMessageKind.ServerRpcType;
                        break;
                    }
                }
                if (IsEngineAttribute(attr, "ClientRpcAttribute"))
                {
                    if (decl is StructDeclarationSyntax)
                    {
                        kind = NetMessageKind.ClientRpcType;
                        break;
                    }
                }
            }
            if (kind == null)
                return null;

            string codeQualifiedName = symbol.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
            string fullyQualifiedName = symbol.CanonicalName();
            ulong messageTypeId = GeneratorTypes.TypeId(fullyQualifiedName);

            // Collect fields in declaration order (the postcard wire layout is
            // field-order concatenation with no length prefix for structs),
            // then public settable properties.
            List<NetFieldInfo> fields = new List<NetFieldInfo>();
            List<NetFieldViolation> violations = new List<NetFieldViolation>();
            var classifier = new NetTypeClassifier(ctx.SemanticModel.Compilation);
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IFieldSymbol field)
                    continue;
                if (field.IsStatic || field.IsConst)
                    continue;
                // A property's backing field goes through the property below.
                if (field.AssociatedSymbol is IPropertySymbol)
                    continue;
                AddField(field, field.Type, isProperty: false);
            }
            foreach (ISymbol member in symbol.GetMembers())
            {
                if (member is not IPropertySymbol prop)
                    continue;
                if (prop.IsStatic || prop.IsIndexer)
                    continue;
                if (prop.DeclaredAccessibility != Accessibility.Public)
                    continue;
                if (prop.SetMethod == null)
                    continue;
                AddField(prop, prop.Type, isProperty: true);
            }

            void AddField(ISymbol member, ITypeSymbol type, bool isProperty)
            {
                NetWireType? wire = classifier.ClassifyMember(member, type, out string reason);
                if (wire != null)
                {
                    fields.Add(new NetFieldInfo(member.Name, isProperty, wire));
                    return;
                }
                Location loc = member.Locations.Length > 0 ? member.Locations[0] : decl.Identifier.GetLocation();
                violations.Add(new NetFieldViolation(member.Name, type.CanonicalName(), reason, loc));
            }

            bool isStruct = decl is StructDeclarationSyntax;
            bool implementsINetMessage = ImplementsINetMessage(symbol);
            return new NetMessageInfo(
                fullyQualifiedName,
                codeQualifiedName,
                symbol.Name,
                messageTypeId,
                kind.Value,
                isStruct,
                implementsINetMessage,
                defaultChannel,
                fields,
                violations,
                decl.Identifier.GetLocation()
            );
        }
    }
}
