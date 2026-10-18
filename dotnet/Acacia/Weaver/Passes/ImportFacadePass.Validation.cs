using System.Buffers.Binary;
using System.Text;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class ImportFacadePass
{
    private static void ThrowIfUnsupportedSerializedFields(
        ModuleDefinition module, IReadOnlyList<TypeDefinition> scripts)
    {
        var affected = new List<string>();
        int fieldCount = 0;
        foreach (TypeDefinition script in scripts)
        {
            List<string> fields = CollectSerializedFieldNames(script);
            fieldCount += fields.Count;
            foreach (string field in fields)
            {
                affected.Add($"{script.FullName}.{field}");
            }
        }

        if (fieldCount == 0)
        {
            return;
        }

        throw new WeaverException(
            $"Acacia.Weaver : error ACACIAIMPORT001 : imported assembly " +
            $"'{module.Assembly.Name.Name}' ships {fieldCount} serialized field(s) that import " +
            "weaving cannot yet move into authoritative ECS storage: " +
            $"{string.Join(", ", affected)}. The build is stopped rather than registering " +
            "scripts with facade-only field support. Rebuild the library from source inside an " +
            "Acacia project, or remove serialized fields until full prebuilt field weaving is available.");
    }

    private static TypeDefinition ResolveScriptRuntime(ModuleDefinition module)
    {
        AssemblyNameReference engineReference = module.AssemblyReferences
            .FirstOrDefault(reference => reference.Name == EngineAssemblyName)
            ?? throw new WeaverException(
                $"import target '{module.Assembly.Name.Name}' does not reference '{EngineAssemblyName}'; " +
                "a prebuilt game library must be compiled against the engine to be import-woven.");

        AssemblyDefinition engineAssembly;
        try
        {
            engineAssembly = module.AssemblyResolver.Resolve(engineReference);
        }
        catch (AssemblyResolutionException ex)
        {
            throw new WeaverException(
                $"could not resolve '{EngineAssemblyName}' from the supplied reference paths while " +
                "import-weaving; the weaver needs the engine implementation assembly to synthesize " +
                "script registration.",
                ex);
        }

        return engineAssembly.MainModule.GetType(ScriptRuntimeFullName)
            ?? throw new WeaverException(
                $"'{EngineAssemblyName}' does not define '{ScriptRuntimeFullName}'; the referenced engine " +
                "assembly predates the script registration API the import weaver targets.");
    }

    private static bool IsEngineType(TypeReference type, string fullName) =>
        IsExactTypeIdentity(type, fullName, EngineAssemblyName);

    private static bool IsExactTypeIdentity(
        TypeReference type,
        string fullName,
        string assemblyName)
    {
        if (!string.Equals(type.FullName, fullName, StringComparison.Ordinal))
            return false;
        try
        {
            TypeDefinition? definition = type.Resolve();
            return definition is not null &&
                IsExactTypeDefinition(definition, fullName, assemblyName);
        }
        catch (AssemblyResolutionException)
        {
            return false;
        }
    }

    private static bool IsExactTypeDefinition(
        TypeDefinition type,
        string fullName,
        string assemblyName) =>
        string.Equals(type.FullName, fullName, StringComparison.Ordinal) &&
        string.Equals(type.Module.Assembly.Name.Name, assemblyName, StringComparison.Ordinal);

    private static bool InheritsAcaciaScript(TypeDefinition type)
    {
        TypeReference? baseRef = type.BaseType;
        while (baseRef is not null)
        {
            if (IsEngineType(baseRef, AcaciaScriptFullName))
            {
                return true;
            }
            TypeDefinition? baseDef = baseRef.Resolve();
            if (baseDef is null)
            {
                return false;
            }
            baseRef = baseDef.BaseType;
        }
        return false;
    }

    internal static bool ContainsDataAssets(ModuleDefinition module)
    {
        foreach (TypeDefinition type in EnumerateTypes(module.Types))
        {
            if (!type.IsInterface && InheritsEngineType(type, AcaciaDataFullName))
            {
                return true;
            }
        }
        return false;
    }

    private static IEnumerable<TypeDefinition> EnumerateTypes(
        IEnumerable<TypeDefinition> roots)
    {
        foreach (TypeDefinition type in roots)
        {
            yield return type;
            foreach (TypeDefinition nested in EnumerateTypes(type.NestedTypes))
                yield return nested;
        }
    }

    private static bool InheritsEngineType(TypeDefinition type, string baseFullName)
    {
        TypeReference? baseRef = type.BaseType;
        while (baseRef is not null)
        {
            if (IsEngineType(baseRef, baseFullName))
            {
                return true;
            }
            TypeDefinition? baseDef = baseRef.Resolve();
            if (baseDef is null)
            {
                return false;
            }
            baseRef = baseDef.BaseType;
        }
        return false;
    }

    private static ushort ComputeCallbackMask(TypeDefinition type)
    {
        var interfaceNames = new HashSet<string>(System.StringComparer.Ordinal);
        var visited = new HashSet<string>(System.StringComparer.Ordinal);
        for (TypeDefinition? current = type; current is not null;)
        {
            foreach (InterfaceImplementation impl in current.Interfaces)
            {
                CollectInterfaceNames(impl.InterfaceType, interfaceNames, visited);
            }
            current = current.BaseType?.Resolve();
        }

        ushort mask = 0;
        foreach (string name in interfaceNames)
        {
            switch (name)
            {
                case ManagedTypeNames.IStart: mask |= CbStart; break;
                case ManagedTypeNames.IUpdate: mask |= CbUpdate; break;
                case ManagedTypeNames.IFixedUpdate: mask |= CbFixed; break;
                case ManagedTypeNames.ILateUpdate: mask |= CbLate; break;
                case ManagedTypeNames.IOnDestroy: mask |= CbDestroy; break;
                case ManagedTypeNames.IAwake: mask |= CbAwake; break;
                case ManagedTypeNames.IOnEnable: mask |= CbOnEnable; break;
                case ManagedTypeNames.IOnDisable: mask |= CbOnDisable; break;
                case ManagedTypeNames.IOnApplicationQuit: mask |= CbApplicationQuit; break;
                case ManagedTypeNames.IOnApplicationFocusGained:
                    mask |= CbApplicationFocusGained;
                    break;
                case ManagedTypeNames.IOnApplicationFocusLost:
                    mask |= CbApplicationFocusLost;
                    break;
            }
        }
        return mask;
    }

    private static void CollectInterfaceNames(
        TypeReference interfaceRef,
        HashSet<string> accumulator,
        HashSet<string> visited)
    {
        string identity = interfaceRef.Scope + "|" + interfaceRef.FullName;
        if (!visited.Add(identity))
        {
            return;
        }
        if (interfaceRef.FullName.StartsWith(
                ManagedTypeNames.EngineInterfacePrefix,
                StringComparison.Ordinal) &&
            IsEngineType(interfaceRef, interfaceRef.FullName))
        {
            accumulator.Add(interfaceRef.FullName);
        }
        TypeDefinition? definition = interfaceRef.Resolve();
        if (definition is null)
        {
            return;
        }
        foreach (InterfaceImplementation impl in definition.Interfaces)
        {
            CollectInterfaceNames(impl.InterfaceType, accumulator, visited);
        }
    }

    private static List<string> CollectSerializedFieldNames(TypeDefinition type)
    {
        var names = new List<string>();
        for (TypeDefinition? current = type; current is not null;)
        {
            foreach (FieldDefinition field in current.Fields)
            {
                if (field.IsStatic || field.IsLiteral)
                {
                    continue;
                }
                if (field.CustomAttributes.Any(attribute =>
                        IsExactTypeIdentity(
                            attribute.AttributeType,
                            "System.NonSerializedAttribute",
                            SystemAssemblyName)))
                {
                    continue;
                }
                bool serialized = field.IsPublic ||
                    field.CustomAttributes.Any(attribute =>
                        IsEngineType(attribute.AttributeType, SerializeFieldAttributeFullName));
                if (serialized)
                {
                    names.Add(field.Name);
                }
            }
            current = current.BaseType?.Resolve();
            if (current is not null &&
                IsExactTypeDefinition(current, AcaciaScriptFullName, EngineAssemblyName))
            {
                break;
            }
        }
        return names;
    }

    private sealed class ScriptModel
    {
        public ScriptModel(
            TypeDefinition type, MethodDefinition ctor, string fullName, ulong typeId, ushort callbackMask,
            int executionOrder, List<RequiredComponent> requiredComponents, string dimension)
        {
            Type = type;
            Ctor = ctor;
            FullName = fullName;
            TypeId = typeId;
            CallbackMask = callbackMask;
            ExecutionOrder = executionOrder;
            RequiredComponents = requiredComponents;
            Dimension = dimension;
        }

        public TypeDefinition Type { get; }
        public MethodDefinition Ctor { get; }
        public string FullName { get; }
        public ulong TypeId { get; }
        public ushort CallbackMask { get; }
        public int ExecutionOrder { get; }
        public List<RequiredComponent> RequiredComponents { get; }
        public string Dimension { get; }
    }

    // One [RequireComponent] of a script: the descriptor key of what it names
    // and, when that is a script, its type id.
    private sealed record RequiredComponent(string DescriptorKey, ulong? ScriptTypeId);

    // Imported references to the engine's ScriptRuntime registration API plus the
    // per-script Func<T> constructor, all resolved once per weave.
    private sealed class ScriptRuntimeApi
    {
        private readonly ModuleDefinition _module;
        private readonly TypeReference _funcOpen;

        public ScriptRuntimeApi(ModuleDefinition module, TypeDefinition scriptRuntime)
        {
            _module = module;

            RegisterScript = Import(module, scriptRuntime, "RegisterScript",
                m => !m.HasGenericParameters && m.Parameters.Count == 4);
            RegisterManagedScriptFactoryGeneric = Import(module, scriptRuntime, "RegisterManagedScriptFactory",
                m => m.HasGenericParameters && m.GenericParameters.Count == 1);
            SetScriptExecutionOrder = Import(module, scriptRuntime, "SetScriptExecutionOrder",
                m => m.Parameters.Count == 2);
            SetScriptRequiredComponents = Import(module, scriptRuntime, "SetScriptRequiredComponents",
                m => m.Parameters.Count == 2);
            SetScriptRequiredNativeComponents = Import(module, scriptRuntime, "SetScriptRequiredNativeComponents",
                m => m.Parameters.Count == 2);

            // Reference System.Func`1 through the module's own core-library scope so
            // no new (implementation) assembly reference is introduced.
            _funcOpen = new TypeReference("System", "Func`1", module, module.TypeSystem.CoreLibrary);
            _funcOpen.GenericParameters.Add(new GenericParameter(_funcOpen));
        }

        public MethodReference RegisterScript { get; }
        public MethodReference RegisterManagedScriptFactoryGeneric { get; }
        public MethodReference SetScriptExecutionOrder { get; }
        public MethodReference SetScriptRequiredComponents { get; }
        public MethodReference SetScriptRequiredNativeComponents { get; }

        // `Func<T>::.ctor(object, native int)` for the delegate-creation sequence.
        public MethodReference FuncCtor(TypeReference argument)
        {
            var instance = new GenericInstanceType(_funcOpen);
            instance.GenericArguments.Add(argument);
            var ctor = new MethodReference(".ctor", _module.TypeSystem.Void, instance)
            {
                HasThis = true,
            };
            ctor.Parameters.Add(new ParameterDefinition(_module.TypeSystem.Object));
            ctor.Parameters.Add(new ParameterDefinition(_module.TypeSystem.IntPtr));
            return ctor;
        }

        private static MethodReference Import(
            ModuleDefinition module, TypeDefinition owner, string name, System.Func<MethodDefinition, bool> predicate)
        {
            MethodDefinition method = owner.Methods.FirstOrDefault(m => m.Name == name && predicate(m))
                ?? throw new WeaverException(
                    $"'{ScriptRuntimeFullName}' has no '{name}' overload matching the import weaver's " +
                    "expected shape; the referenced engine assembly is incompatible with this weaver.");
            return module.ImportReference(method);
        }
    }

    private static ulong ComputeFieldlessScriptLayoutId()
    {
        var bytes = new List<byte>();
        byte[] marker = Encoding.UTF8.GetBytes("acacia-script-packet-layout-v1");
        AddUInt32(bytes, checked((uint)marker.Length));
        bytes.AddRange(marker);
        bytes.Add(0);
        AddUInt32(bytes, 0);
        AddUInt32(bytes, 1);
        AddUInt32(bytes, 0);
        AddUInt32(bytes, 0);
        ulong layoutId = XxHash64.Hash(bytes.ToArray());
        if (layoutId == 0)
            throw new InvalidOperationException("The fieldless script layout ID is reserved zero.");
        return layoutId;

        static void AddUInt32(List<byte> target, uint value)
        {
            Span<byte> encoded = stackalloc byte[sizeof(uint)];
            BinaryPrimitives.WriteUInt32LittleEndian(encoded, value);
            target.AddRange(encoded.ToArray());
        }
    }
}
