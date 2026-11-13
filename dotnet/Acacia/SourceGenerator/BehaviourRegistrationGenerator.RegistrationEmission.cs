using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Globalization;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        private static string ModuleFacadeNamespace(string? assemblyName)
        {
            string name = string.IsNullOrEmpty(assemblyName) ? "GameAssembly" : assemblyName!;
            ulong hash = XxHash64.Hash(Encoding.UTF8.GetBytes(name));
            string suffix = ((uint)hash).ToString("x8", CultureInfo.InvariantCulture);
            return $"{ModuleFacadeRootNamespace}.{SanitizeNamespaceSegment(name)}_{suffix}";
        }

        private static string SanitizeNamespaceSegment(string value)
        {
            StringBuilder sb = new StringBuilder(value.Length);
            foreach (char c in value)
            {
                sb.Append(char.IsLetterOrDigit(c) || c == '_' ? c : '_');
            }
            if (sb.Length == 0 || char.IsDigit(sb[0]))
            {
                sb.Insert(0, '_');
            }
            return sb.ToString();
        }

        // Walks the referenced assemblies of the entry compilation once, returning
        // the fully-qualified facade calls to drive plus the names of assemblies
        // that ship scripts but were never woven (for ACACIA006).
        private static ReferencedModuleScan ScanReferencedModules(Compilation compilation)
        {
            INamedTypeSymbol? acaciaScript = compilation.GetTypeByMetadataName("Acacia.Engine.AcaciaScript");
            INamedTypeSymbol? inputProvider = compilation.GetTypeByMetadataName("Acacia.Engine.InputDeviceProvider");
            List<string> facades = new List<string>();
            List<string> unwoven = new List<string>();

            foreach (IAssemblySymbol asm in compilation.SourceModule.ReferencedAssemblySymbols)
            {
                // Only assemblies that reference Acacia.Engine can contain scripts or
                // our generated facade; skip the BCL/third-party libraries entirely.
                //
                // This is also what (correctly) exempts Acacia.Engine ITSELF from
                // ACACIA006. The engine defines AcaciaScript and ships engine-side
                // subclasses (Cinemachine, Timeline, AgentBrain), but it is the one
                // AcaciaScript-bearing assembly that does not reference "Acacia.Engine"
                // (it *is* Acacia.Engine), so AssemblyReferencesEngine returns false and
                // it never reaches the facade/unwoven checks below. The exemption is
                // therefore keyed on assembly identity, not a brittle name match against
                // the engine's own DLL name. Engine components register through a
                // DIFFERENT mechanism than game facades: the engine's own generated
                // Acacia.Engine.ScriptRegistration.RegisterAll() is called by name from
                // the runtime bootstrap (see BuildGeneratedModuleFacade), so no
                // per-assembly facade is expected or required for it. The engine being
                // IL-woven at engine build (it now carries [AcaciaWeaved]) does not
                // affect this scan, which keys on the facade type and AcaciaScript
                // subclasses, never on the weave marker.
                if (!AssemblyReferencesEngine(asm))
                    continue;

                INamedTypeSymbol? facade = FindGeneratedModuleFacade(asm);
                if (facade != null)
                {
                    facades.Add(facade.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat));
                    continue;
                }

                if ((acaciaScript != null && ContainsConcreteSubclass(asm.GlobalNamespace, acaciaScript)) ||
                    (inputProvider != null && ContainsConcreteSubclass(asm.GlobalNamespace, inputProvider)))
                {
                    unwoven.Add(asm.Name);
                }
            }

            facades.Sort(StringComparer.Ordinal);
            unwoven.Sort(StringComparer.Ordinal);
            return new ReferencedModuleScan(
                ImmutableArray.CreateRange(facades),
                ImmutableArray.CreateRange(unwoven));
        }

        private static bool AssemblyReferencesEngine(IAssemblySymbol asm)
        {
            foreach (IModuleSymbol module in asm.Modules)
            {
                foreach (AssemblyIdentity identity in module.ReferencedAssemblies)
                {
                    if (string.Equals(identity.Name, "Acacia.Engine", StringComparison.Ordinal))
                        return true;
                }
            }
            return false;
        }

        private static INamedTypeSymbol? FindGeneratedModuleFacade(IAssemblySymbol asm)
        {
            INamespaceSymbol? modulesNs = GetChildNamespace(
                GetChildNamespace(
                    GetChildNamespace(asm.GlobalNamespace, "Acacia"),
                    "Generated"),
                "Modules");
            if (modulesNs == null)
                return null;

            foreach (INamespaceSymbol child in modulesNs.GetNamespaceMembers())
            {
                foreach (INamedTypeSymbol type in child.GetTypeMembers(ModuleFacadeTypeName))
                {
                    if (type.DeclaredAccessibility == Accessibility.Public)
                        return type;
                }
            }
            return null;
        }

        private static INamespaceSymbol? GetChildNamespace(INamespaceSymbol? parent, string name)
        {
            if (parent == null)
                return null;
            foreach (INamespaceSymbol child in parent.GetNamespaceMembers())
            {
                if (string.Equals(child.Name, name, StringComparison.Ordinal))
                    return child;
            }
            return null;
        }

        private static bool ContainsConcreteSubclass(INamespaceSymbol ns, INamedTypeSymbol acaciaScript)
        {
            foreach (INamedTypeSymbol type in ns.GetTypeMembers())
            {
                if (TypeOrNestedIsConcreteSubclass(type, acaciaScript))
                    return true;
            }
            foreach (INamespaceSymbol child in ns.GetNamespaceMembers())
            {
                if (ContainsConcreteSubclass(child, acaciaScript))
                    return true;
            }
            return false;
        }

        private static bool TypeOrNestedIsConcreteSubclass(INamedTypeSymbol type, INamedTypeSymbol acaciaScript)
        {
            if (type.TypeKind == TypeKind.Class && !type.IsAbstract)
            {
                for (INamedTypeSymbol? current = type.BaseType; current != null; current = current.BaseType)
                {
                    if (SymbolEqualityComparer.Default.Equals(current, acaciaScript))
                        return true;
                }
            }
            foreach (INamedTypeSymbol nested in type.GetTypeMembers())
            {
                if (TypeOrNestedIsConcreteSubclass(nested, acaciaScript))
                    return true;
            }
            return false;
        }

        private sealed class ReferencedModuleScan : IEquatable<ReferencedModuleScan>
        {
            public ReferencedModuleScan(ImmutableArray<string> moduleFacades, ImmutableArray<string> unwovenAssemblies)
            {
                ModuleFacades = moduleFacades;
                UnwovenAssemblies = unwovenAssemblies;
            }

            public ImmutableArray<string> ModuleFacades { get; }

            public ImmutableArray<string> UnwovenAssemblies { get; }

            public bool Equals(ReferencedModuleScan? other)
            {
                if (other is null)
                    return false;
                return ModuleFacades.SequenceEqual(other.ModuleFacades, StringComparer.Ordinal)
                    && UnwovenAssemblies.SequenceEqual(other.UnwovenAssemblies, StringComparer.Ordinal);
            }

            public override bool Equals(object? obj) => Equals(obj as ReferencedModuleScan);

            public override int GetHashCode()
            {
                int hash = 17;
                foreach (string facade in ModuleFacades)
                    hash = (hash * 31) + StringComparer.Ordinal.GetHashCode(facade);
                foreach (string name in UnwovenAssemblies)
                    hash = (hash * 31) + StringComparer.Ordinal.GetHashCode(name);
                return hash;
            }
        }

        private static string BuildRegistration(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class ScriptRegistration");
            sb.AppendLine("    {");
            foreach (BehaviourInfo b in behaviours)
            {
                sb.AppendLine($"        private static ulong Type_{b.TypeId:X16} => 0UL;");
            }
            if (behaviours.Count != 0)
                sb.AppendLine();
            sb.AppendLine("        internal static void RegisterManagedFactories()");
            sb.AppendLine("        {");
            foreach (BehaviourInfo b in behaviours)
            {
                string runtimeName = b.FullyQualifiedName;
                sb.AppendLine($"            ScriptRuntime.RegisterManagedScriptFactory<{b.CodeQualifiedName}>(0x{b.TypeId:X16}UL, Type_{b.TypeId:X16}, {JsonString(runtimeName)}, 0x{b.CallbackMask:X4}, static () => new {b.CodeQualifiedName}());");
            }
            AppendScriptMethodTables(sb, behaviours);
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        internal static void RegisterAll()");
            sb.AppendLine("        {");
            sb.AppendLine("            RegisterManagedFactories();");
            foreach (BehaviourInfo b in behaviours)
            {
                string runtimeName = b.FullyQualifiedName;
                sb.AppendLine($"            ScriptRuntime.RegisterScript(0x{b.TypeId:X16}UL, Type_{b.TypeId:X16}, {JsonString(runtimeName)}, 0x{b.CallbackMask:X4});");
                if (b.ExecutionOrder != 0)
                {
                    sb.AppendLine($"            ScriptRuntime.SetScriptExecutionOrder(0x{b.TypeId:X16}UL, {b.ExecutionOrder});");
                }
                List<ulong> requiredScripts = b.RequiredComponents
                    .Where(required => required.ScriptTypeId.HasValue)
                    .Select(required => required.ScriptTypeId!.Value)
                    .ToList();
                if (requiredScripts.Count > 0)
                {
                    sb.Append($"            ScriptRuntime.SetScriptRequiredComponents(0x{b.TypeId:X16}UL, new ulong[] {{ ");
                    sb.Append(string.Join(", ", requiredScripts.Select(id => $"0x{id:X16}UL")));
                    sb.AppendLine(" });");
                }
                List<string> requiredNative = b.RequiredComponents
                    .Where(required => !required.ScriptTypeId.HasValue)
                    .Select(required => required.DescriptorKey)
                    .ToList();
                if (requiredNative.Count > 0)
                {
                    sb.Append($"            ScriptRuntime.SetScriptRequiredNativeComponents(0x{b.TypeId:X16}UL, new string[] {{ ");
                    sb.Append(string.Join(", ", requiredNative.Select(JsonString)));
                    sb.AppendLine(" });");
                }
            }
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildRuntimeBootstrap(ImmutableArray<string> moduleFacades)
        {
            StringBuilder sb = new StringBuilder();

            // Emits `<facade>.<method>();` for every referenced game module so the
            // entry bootstrap drives registration for library assemblies too.
            void AppendModuleCalls(string indent, string method)
            {
                foreach (string facade in moduleFacades)
                {
                    sb.AppendLine($"{indent}{facade}.{method}();");
                }
            }

            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using System.Runtime.InteropServices;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    public static class GeneratedRuntimeBootstrap");
            sb.AppendLine("    {");
            sb.AppendLine("        [System.Runtime.CompilerServices.ModuleInitializer]");
            sb.AppendLine("        public static void Initialize()");
            sb.AppendLine("        {");
            sb.AppendLine("            if (!ScriptRuntime.IsInEditorPluginContext)");
            sb.AppendLine("                InitializeManagedOnly();");
            // NativeLibrary.SetDllImportResolver is per-assembly, so user-script
            // native imports are only covered if the resolver is installed on
            // THIS (the user game) assembly.
            sb.AppendLine("            ScriptBridge.InstallPluginResolver(typeof(GeneratedRuntimeBootstrap).Assembly);");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#if ACACIA_BROWSER");
            sb.AppendLine("        public static int Main() => 0;");
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("#if !ACACIA_BROWSER");
            // Native AOT FFI exports use named EntryPoints.
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"acacia_managed_init\")]");
            sb.AppendLine("        public static int NativeInit(nint fieldMapPath, int fieldMapPathLength)");
            sb.AppendLine("        {");
            sb.AppendLine("            ScriptRuntime.SetHostFieldMapPath(fieldMapPath, fieldMapPathLength);");
            sb.AppendLine("            return InitializeForAcaciaHostManaged();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"acacia_managed_version\")]");
            sb.AppendLine("        public static int NativeVersion()");
            sb.AppendLine("        {");
            // Forwarded rather than emitted as a literal: the handshake has to
            // report the capabilities of the engine assembly this game assembly
            // is loaded with, not the one it happened to compile against.
            sb.AppendLine("            return ManagedAbi.Handshake;");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_script_dispatch_packet\")]");
            sb.AppendLine("        public static uint NativeDispatchPacket(nint packetPtr, uint packetLen) => ScriptBridge.InvokeDispatchPacket(packetPtr, packetLen);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_enter\")]");
            sb.AppendLine("        public static int NativePlayEnter(nint bufPtr, int bufLen, nint outBufPtrPtr, nint outBufLenPtr) => PlayModeRuntime.InvokeEnter(bufPtr, bufLen, outBufPtrPtr, outBufLenPtr);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_begin_generation\")]");
            sb.AppendLine("        public static int NativePlayBeginGeneration() => PlayModeRuntime.InvokeBeginGeneration();");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_begin_exit\")]");
            sb.AppendLine("        public static int NativePlayBeginExit() => PlayModeRuntime.InvokeBeginExit();");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_exit\")]");
            sb.AppendLine("        public static int NativePlayExit() => PlayModeRuntime.InvokeExit();");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_play_free\")]");
            sb.AppendLine("        public static void NativePlayFree(nint ptr) => PlayModeRuntime.InvokeFree(ptr);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_data_load\")]");
            sb.AppendLine("        public static int NativeDataLoad(nint assetIdPtr, int assetIdLen, ulong typeId, nint payloadPtr, int payloadLen) => DataBridge.InvokeLoadDataAsset(assetIdPtr, assetIdLen, typeId, payloadPtr, payloadLen);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_data_evict\")]");
            sb.AppendLine("        public static int NativeDataEvict(nint assetIdPtr, int assetIdLen) => DataBridge.InvokeEvictDataAsset(assetIdPtr, assetIdLen);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_data_reload\")]");
            sb.AppendLine("        public static int NativeDataReload(nint assetIdPtr, int assetIdLen, nint payloadPtr, int payloadLen) => DataBridge.InvokeReloadDataAsset(assetIdPtr, assetIdLen, payloadPtr, payloadLen);");
            sb.AppendLine();
            // ILC only exports [UnmanagedCallersOnly] entry points defined in the
            // ENTRY assembly, and this bootstrap is the entry assembly's whole
            // export surface. Every symbol the Rust dlopen host resolves
            // (crates/acacia-script-cs/src/hosting/nativeaot/dlopen.rs) must
            // therefore be forwarded here; the engine's own [UnmanagedCallersOnly]
            // twins are never exported from a shared-library publish.
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_register_plugin_library\")]");
            sb.AppendLine("        public static void NativeRegisterPluginLibrary(nint namePtr, int nameLen, nint pathPtr, int pathLen) => ScriptBridge.InvokeRegisterPluginLibrary(namePtr, nameLen, pathPtr, pathLen);");
            sb.AppendLine();
            sb.AppendLine("        [UnmanagedCallersOnly(EntryPoint = \"managed_unregister_plugin_library\")]");
            sb.AppendLine("        public static void NativeUnregisterPluginLibrary(nint namePtr, int nameLen) => ScriptBridge.InvokeUnregisterPluginLibrary(namePtr, nameLen);");
            sb.AppendLine();
            // Native AOT host entry (called from crates/acacia-script-cs/src/hosting/bridge.rs).
            // Calls InitializeForAcaciaHostManaged(), which stays `internal` so it
            // is reachable elsewhere in the game assembly but not exposed outside it.
            sb.AppendLine("        [UnmanagedCallersOnly]");
            sb.AppendLine("        public static int InitializeForAcaciaHost()");
            sb.AppendLine("        {");
            sb.AppendLine("            return InitializeForAcaciaHostManaged();");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("        internal static int InitializeForAcaciaHostManaged()");
            sb.AppendLine("        {");
            sb.AppendLine("            try");
            sb.AppendLine("            {");
            sb.AppendLine("                ScriptRuntime.BeginScriptRegistration();");
            sb.AppendLine("                GeneratedReferenceFactoryRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterReferenceFactories");
            sb.AppendLine("                if (ScriptRuntime.HasNativeRegistrationHost)");
            sb.AppendLine("                {");
            sb.AppendLine("                    ScriptRegistration.RegisterAll();");
            AppendModuleCalls("                    ", "RegisterScriptsForNativeHost");
            sb.AppendLine("                    ScriptRuntime.LoadFieldMapForRegisteredScripts();");
            sb.AppendLine("                    DataRegistration.RegisterAll();");
            AppendModuleCalls("                    ", "RegisterData");
            sb.AppendLine("                }");
            sb.AppendLine("                else");
            sb.AppendLine("                {");
            sb.AppendLine("                    ScriptRegistration.RegisterManagedFactories();");
            AppendModuleCalls("                    ", "RegisterScriptFactoriesManagedOnly");
            sb.AppendLine("                }");
            sb.AppendLine("                GeneratedScriptSerializer.Register();");
            AppendModuleCalls("                ", "RegisterSerializers");
            sb.AppendLine("                GeneratedInputProviderRegistration.RegisterLayouts();");
            AppendModuleCalls("                ", "RegisterInputLayouts");
            sb.AppendLine("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT");
            sb.AppendLine("                InputProviderRegistration.FinishRegistration();");
            sb.AppendLine("#endif");
            sb.AppendLine("                GeneratedInputProviderRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterInputProviders");
            sb.AppendLine("                return 0;");
            sb.AppendLine("            }");
            sb.AppendLine("            catch (System.Exception ex)");
            sb.AppendLine("            {");
            sb.AppendLine("                var message = ex.ToString();");
            sb.AppendLine("                ManagedBootstrapError.Report(message);");
            sb.AppendLine("                System.Console.Error.WriteLine(\"Acacia managed bootstrap failed: \" + message);");
            sb.AppendLine("                return -1;");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#if ACACIA_BROWSER");
            sb.AppendLine("        internal static int InitializeForAcaciaBrowserHostManaged()");
            sb.AppendLine("        {");
            sb.AppendLine("            try");
            sb.AppendLine("            {");
            sb.AppendLine("                ScriptRuntime.BeginScriptRegistration();");
            sb.AppendLine("                GeneratedReferenceFactoryRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterReferenceFactories");
            sb.AppendLine("                ScriptRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterScriptsForNativeHost");
            sb.AppendLine("                ScriptRuntime.CommitScriptRegistration();");
            sb.AppendLine("                DataRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterData");
            sb.AppendLine("                GeneratedScriptSerializer.Register();");
            AppendModuleCalls("                ", "RegisterSerializers");
            sb.AppendLine("                GeneratedInputProviderRegistration.RegisterLayouts();");
            AppendModuleCalls("                ", "RegisterInputLayouts");
            sb.AppendLine("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT");
            sb.AppendLine("                InputProviderRegistration.FinishRegistration();");
            sb.AppendLine("#endif");
            sb.AppendLine("                GeneratedInputProviderRegistration.RegisterAll();");
            AppendModuleCalls("                ", "RegisterInputProviders");
            sb.AppendLine("                return 0;");
            sb.AppendLine("            }");
            sb.AppendLine("            catch (System.Exception ex)");
            sb.AppendLine("            {");
            sb.AppendLine("                System.Console.Error.WriteLine(\"Acacia browser managed bootstrap failed: \" + ex);");
            sb.AppendLine("                return -1;");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine();
            sb.AppendLine("#endif");
            sb.AppendLine();
            sb.AppendLine("        private static void InitializeManagedOnly()");
            sb.AppendLine("        {");
            sb.AppendLine("            GeneratedReferenceFactoryRegistration.RegisterAll();");
            AppendModuleCalls("            ", "RegisterReferenceFactories");
            sb.AppendLine("            ScriptRegistration.RegisterManagedFactories();");
            AppendModuleCalls("            ", "RegisterScriptFactoriesManagedOnly");
            sb.AppendLine("            GeneratedScriptSerializer.Register();");
            AppendModuleCalls("            ", "RegisterSerializers");
            sb.AppendLine("            GeneratedInputProviderRegistration.RegisterLayouts();");
            AppendModuleCalls("            ", "RegisterInputLayouts");
            sb.AppendLine("#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT");
            sb.AppendLine("            InputProviderRegistration.FinishRegistration();");
            sb.AppendLine("#endif");
            sb.AppendLine("            GeneratedInputProviderRegistration.RegisterAll();");
            AppendModuleCalls("            ", "RegisterInputProviders");
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string BuildFactory(List<BehaviourInfo> behaviours)
        {
            StringBuilder sb = new StringBuilder();
            sb.AppendLine("// <auto-generated/>");
            sb.AppendLine("#nullable enable");
            sb.AppendLine("using Acacia.Engine;");
            sb.AppendLine();
            sb.AppendLine("namespace Acacia.Engine");
            sb.AppendLine("{");
            sb.AppendLine("    internal static class ScriptFactory");
            sb.AppendLine("    {");
            sb.AppendLine("        internal static AcaciaScript? Create(ulong id) => id switch");
            sb.AppendLine("        {");
            foreach (BehaviourInfo b in behaviours)
            {
                sb.AppendLine($"            0x{b.TypeId:X16}UL => new {b.CodeQualifiedName}(),");
            }
            sb.AppendLine("            _ => null,");
            sb.AppendLine("        };");
            sb.AppendLine();
            sb.AppendLine("        internal static bool TryCreateByName(string name, out ulong id, out ushort callbackMask, out AcaciaScript? instance)");
            sb.AppendLine("        {");
            sb.AppendLine("            switch (name)");
            sb.AppendLine("            {");

            foreach (BehaviourInfo b in behaviours)
            {
                sb.AppendLine($"                case {JsonString(b.FullyQualifiedName)}:");
                sb.AppendLine($"                    id = 0x{b.TypeId:X16}UL;");
                sb.AppendLine($"                    callbackMask = 0x{b.CallbackMask:X4};");
                sb.AppendLine($"                    instance = new {b.CodeQualifiedName}();");
                sb.AppendLine("                    return true;");
            }

            sb.AppendLine("                default:");
            sb.AppendLine("                    id = 0UL;");
            sb.AppendLine("                    callbackMask = 0;");
            sb.AppendLine("                    instance = null;");
            sb.AppendLine("                    return false;");
            sb.AppendLine("            }");
            sb.AppendLine("        }");
            sb.AppendLine("    }");
            sb.AppendLine("}");
            return sb.ToString();
        }

        private static string GetStructSimpleName(string codeQualifiedName)
        {
            string name = codeQualifiedName;
            if (name.StartsWith("global::"))
            {
                name = name.Substring("global::".Length);
            }
            int lastDot = name.LastIndexOf('.');
            if (lastDot >= 0)
            {
                name = name.Substring(lastDot + 1);
            }
            return name.Replace("+", "_");
        }

        private static string AccessibilityKeyword(Accessibility accessibility)
        {
            switch (accessibility)
            {
                case Accessibility.Public: return "public ";
                case Accessibility.Internal: return "internal ";
                case Accessibility.Private: return "private ";
                case Accessibility.Protected: return "protected ";
                case Accessibility.ProtectedOrInternal: return "protected internal ";
                case Accessibility.ProtectedAndInternal: return "private protected ";
                default: return string.Empty;
            }
        }

        private static string GetFieldAccessorSuffix(string fieldName)
            => SanitizeIdentifier(fieldName);

        private static string GetGetterName(string fieldName)
            => "__acacia_get_" + GetFieldAccessorSuffix(fieldName);

        private static string GetSetterName(string fieldName)
            => "__acacia_set_" + GetFieldAccessorSuffix(fieldName);

        private static string GetFieldValueExpression(string varName, SerializableFieldInfo field)
        {
            return field.UseAccessor
                ? $"{varName}.{GetGetterName(field.Name)}()"
                : $"{varName}.{field.Name}";
        }

        private static string GetSetFieldStatement(string indent, string varName, SerializableFieldInfo field, string valueExpression)
        {
            if (field.UseAccessor)
                return $"{indent}{varName}.{GetSetterName(field.Name)}({valueExpression});";

            return $"{indent}{varName}.{field.Name} = {valueExpression};";
        }

        private static int GetTypeSize(string typeName)
        {
            switch (typeName)
            {
                case "byte": return 1;
                case "bool": return 1;
                case "short": return 2;
                case "int": return 4;
                case "uint": return 4;
                case "float": return 4;
                case "long": return 8;
                case "ulong": return 8;
                case "double": return 8;
                case "System.Numerics.Vector2": return 8;
                case "System.Numerics.Vector3": return 12;
                case "System.Numerics.Vector4": return 16;
                case "System.Numerics.Quaternion": return 16;
                case "assetRef": return 16;
                case "nodeRef": return 16;
                case "componentRef": return 16;
                default: return 0;
            }
        }

        /// <summary>
        /// The inline serializable fields the managed serializer must still persist:
        /// everything except the fields the weaver backs elsewhere. Every fixed field
        /// — value tags 0..12/14..16 and the asset/node/component references (17/18) — is
        /// woven into a blob-backed property, and every supported dynamic field into a native
        /// DynamicScriptFields-backed property; both live in native ECS storage and
        /// survive an ALC hot-reload there, so persisting them through managed
        /// reflection would fight the authoritative native value.
        /// </summary>
        private static List<SerializableFieldInfo> GetPersistedInlineFields(BehaviourInfo b)
        {
            HashSet<string> wovenNames = new HashSet<string>();
            foreach (FixedNativeFieldInfo field in b.FixedNativeFields)
            {
                wovenNames.Add(field.Name);
            }

            // A woven dynamic field's value lives in native DynamicScriptFields and
            // survives an ALC hot-reload there, so persisting it through the managed
            // serializer would both fail to find a backing field and fight the
            // authoritative native value on restore. Skip it like a fixed field.
            foreach (SerializableFieldInfo field in b.DynamicFields)
            {
                if (IsNativeBackedDynamicField(field))
                    wovenNames.Add(field.Name);
            }

            List<SerializableFieldInfo> persisted = new List<SerializableFieldInfo>();
            foreach (SerializableFieldInfo field in GetInlineSerializableFields(b.SerializableFields))
            {
                if (!field.IsNativeBacked && !wovenNames.Contains(field.Name))
                    persisted.Add(field);
            }

            return persisted;
        }

        private static string SanitizeIdentifier(string value)
        {
            StringBuilder sb = new StringBuilder(value.Length);
            foreach (char ch in value)
            {
                sb.Append(char.IsLetterOrDigit(ch) || ch == '_' ? ch : '_');
            }
            return sb.Length == 0 ? "field" : sb.ToString();
        }

    }
}
