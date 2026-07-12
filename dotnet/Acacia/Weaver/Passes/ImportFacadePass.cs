using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

/// <summary>
/// Import-only pass that IL-synthesizes the per-assembly
/// <c>AcaciaGeneratedModule</c> facade and its script registration for a
/// prebuilt game library the source generator never processed.
/// </summary>
/// <remarks>
/// A vendor may ship a game-library DLL compiled elsewhere against
/// <c>Acacia.Engine</c>: it contains <c>AcaciaScript</c> subclasses but no
/// generated facade and no registration, because the Roslyn source generator
/// (which normally emits both) never ran. Referencing such a DLL used to be a
/// hard ACACIA006 error. Instead we weave it at import: the weaver is IL-in /
/// IL-out and needs no source.
/// <para>
/// This pass reproduces, in IL, the OBSERVABLE registration effect of the
/// generator's <c>ScriptRegistration.RegisterAll</c> /
/// <c>RegisterManagedFactories</c> — the same <c>ScriptRuntime.*</c> calls with
/// the same typeIds, names, callback masks, execution orders, required
/// components, and disallow-multiple flags — and exposes them behind a public
/// facade whose namespace, type name, and four method names match the generator
/// exactly (<see cref="ImportFacadeNaming"/>). The entry assembly's source
/// generator then discovers and drives this facade identically to a source-built
/// library, with no reflection and no per-assembly <c>internal</c> access.
/// </para>
/// <para>
/// Two facade methods are emitted as no-ops on purpose:
/// <c>RegisterData()</c> and <c>RegisterSerializers()</c>. Their generator
/// equivalents forward to assembly-local generated
/// <c>DataRegistration</c> / <c>GeneratedScriptSerializer</c>
/// types built from cross-assembly field maps that a later stage introduces
/// (the FieldScanner does not yet merge maps across assemblies). Imported
/// scripts with serialized fields therefore fail with ACACIAIMPORT001 before
/// any facade or marker is emitted: registering them without ECS-backed field
/// storage would silently corrupt their authored and hot-reload state. Fieldless
/// scripts still register normally. Data assets remain a warning-only gap.
/// </para>
/// <para>
/// Import-weaving rewrites the assembly and therefore invalidates any strong-name
/// signature it carried. This is accepted: signed game packages are rare, and a
/// woven copy (never the original) is what ships.
/// </para>
/// </remarks>
public sealed class ImportFacadePass : IWeaverPass
{
    private const string EngineAssemblyName = "Acacia.Engine";
    private const string ScriptRuntimeFullName = "Acacia.Engine.ScriptRuntime";
    private const string AcaciaScriptName = "AcaciaScript";
    private const string AcaciaDataName = "AcaciaData";
    private const string SerializeFieldAttributeName = "SerializeFieldAttribute";
    private const string RenamedFromAttributeFullName = "Acacia.Engine.RenamedFromAttribute";

    private const byte CbAwake = 1 << 0;
    private const byte CbStart = 1 << 1;
    private const byte CbUpdate = 1 << 2;
    private const byte CbFixed = 1 << 3;
    private const byte CbLate = 1 << 4;
    private const byte CbOnEnable = 1 << 5;
    private const byte CbOnDisable = 1 << 6;
    private const byte CbDestroy = 1 << 7;

    public string Name => "import-facade";

    /// <summary>
    /// True if <paramref name="module"/> already carries a public
    /// <c>AcaciaGeneratedModule</c> facade under <c>Acacia.Generated.Modules.*</c>
    /// (a source-built assembly). Such an assembly needs no import weave.
    /// </summary>
    public static bool ContainsFacade(ModuleDefinition module)
    {
        foreach (TypeDefinition type in module.Types)
        {
            if (type.Name == ImportFacadeNaming.TypeName &&
                type.IsPublic &&
                type.Namespace.StartsWith(ImportFacadeNaming.RootNamespace + ".", System.StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>
    /// True if <paramref name="module"/> references the engine implementation
    /// assembly (the only assemblies that can carry <c>AcaciaScript</c>
    /// subclasses). Mirrors the generator's <c>AssemblyReferencesEngine</c>.
    /// </summary>
    public static bool ReferencesEngine(ModuleDefinition module) =>
        module.AssemblyReferences.Any(reference => reference.Name == EngineAssemblyName);

    /// <summary>The engine assembly itself, which is woven by a different path.</summary>
    public static bool IsEngineAssembly(ModuleDefinition module) =>
        module.Assembly.Name.Name == EngineAssemblyName;

    /// <summary>
    /// The concrete, top-level, non-generic <c>AcaciaScript</c> subclasses in
    /// <paramref name="module"/>, sorted by full name for deterministic output.
    /// Matches the generator's script-selection shape: nested and generic types
    /// are excluded (top-level enumeration + <see cref="TypeDefinition.HasGenericParameters"/>).
    /// </summary>
    public static IReadOnlyList<TypeDefinition> EnumerateScripts(ModuleDefinition module)
    {
        var scripts = new List<TypeDefinition>();
        foreach (TypeDefinition type in module.Types)
        {
            if (type.IsClass &&
                !type.IsAbstract &&
                !type.IsInterface &&
                !type.HasGenericParameters &&
                InheritsAcaciaScript(type))
            {
                scripts.Add(type);
            }
        }
        scripts.Sort((a, b) => System.String.CompareOrdinal(a.FullName, b.FullName));
        return scripts;
    }

    public bool Apply(WeaveContext context)
    {
        ModuleDefinition module = context.Module;

        var scripts = EnumerateScripts(module);
        if (scripts.Count == 0)
        {
            return false;
        }

        // Validation must precede the existing-facade fast path. Otherwise an
        // unmarked script-bearing DLL could carry a synthesized/source-generated
        // facade and bypass the import safety checks entirely.
        ThrowIfUnsupportedSerializedFields(module, scripts);

        // A source-built assembly already has the facade; never emit a second.
        // Fieldless assemblies still reach the marker pass, so the batch can
        // safely retarget and cache the validated copy.
        if (ContainsFacade(module))
        {
            return false;
        }

        TypeDefinition scriptRuntime = ResolveScriptRuntime(module);
        var api = new ScriptRuntimeApi(module, scriptRuntime);

        var models = new List<ScriptModel>();
        var skippedNoCtor = new List<string>();
        foreach (TypeDefinition script in scripts)
        {
            MethodDefinition? ctor = script.Methods.FirstOrDefault(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0);
            if (ctor is null)
            {
                skippedNoCtor.Add(script.FullName);
                continue;
            }
            models.Add(BuildModel(script, ctor));
        }

        ThrowIfTypeIdCollisions(models);

        if (models.Count == 0)
        {
            // Every script was unconstructable; there is nothing to register.
            EmitGapDiagnostics(context, module, skippedNoCtor);
            return false;
        }

        EmitFacade(module, api, models);
        EmitGapDiagnostics(context, module, skippedNoCtor);
        return true;
    }

    private static ScriptModel BuildModel(TypeDefinition script, MethodDefinition ctor)
    {
        // The generator hashes the fully-qualified name (namespace-qualified,
        // '.'-separated, no `global::`) to the typeId and uses that same string
        // as the runtime name. For a top-level non-generic type Cecil's FullName
        // is exactly that string, so the two agree byte-for-byte.
        string fullName = script.FullName;
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
        byte mask = ComputeCallbackMask(script);

        int executionOrder = 0;
        bool disallowMultiple = false;
        var requiredComponents = new List<ulong>();
        List<string> aliases = ReadTypeAliases(script, fullName, typeId);
        foreach (CustomAttribute attr in script.CustomAttributes)
        {
            string attrName = attr.AttributeType.Name;
            if (attrName == "ExecutionOrderAttribute" &&
                attr.ConstructorArguments.Count == 1 &&
                attr.ConstructorArguments[0].Value is int order)
            {
                executionOrder = order;
            }
            else if (attrName == "RequireComponentAttribute" &&
                attr.ConstructorArguments.Count == 1 &&
                attr.ConstructorArguments[0].Value is TypeReference reqType)
            {
                string reqFqn = reqType.FullName.Replace('/', '.');
                requiredComponents.Add(XxHash64.Hash(Encoding.UTF8.GetBytes(reqFqn)));
            }
            else if (attrName == "DisallowMultipleComponentAttribute")
            {
                disallowMultiple = true;
            }
        }

        return new ScriptModel(
            script, ctor, fullName, typeId, mask, executionOrder, disallowMultiple,
            requiredComponents, aliases);
    }

    private static List<string> ReadTypeAliases(
        TypeDefinition script,
        string fullName,
        ulong canonicalTypeId)
    {
        var aliases = new List<string>();
        var seen = new HashSet<string>(System.StringComparer.Ordinal);
        foreach (CustomAttribute attribute in script.CustomAttributes)
        {
            if (!string.Equals(
                attribute.AttributeType.FullName,
                RenamedFromAttributeFullName,
                System.StringComparison.Ordinal))
            {
                continue;
            }

            if (attribute.ConstructorArguments.Count != 1 ||
                attribute.ConstructorArguments[0].Value is not string alias)
            {
                throw InvalidAlias(fullName, "the alias must be a non-null constant string");
            }
            if (alias.Length == 0 ||
                !string.Equals(alias, alias.Trim(), System.StringComparison.Ordinal))
            {
                throw InvalidAlias(
                    fullName,
                    "the alias must not be empty or surrounded by whitespace");
            }
            if (!IsValidTypeName(alias))
            {
                throw InvalidAlias(
                    fullName,
                    $"'{alias}' is not a prior fully-qualified Acacia type name");
            }
            if (string.Equals(alias, fullName, System.StringComparison.Ordinal))
            {
                throw InvalidAlias(fullName, $"'{alias}' is already the current name");
            }
            if (!seen.Add(alias))
            {
                throw InvalidAlias(fullName, $"'{alias}' is declared more than once");
            }
            aliases.Add(alias);
        }

        aliases.Sort(System.StringComparer.Ordinal);
        var ids = new Dictionary<ulong, string>();
        foreach (string alias in aliases)
        {
            ulong aliasId = XxHash64.Hash(Encoding.UTF8.GetBytes(alias));
            if (aliasId == canonicalTypeId)
            {
                throw InvalidAlias(
                    fullName,
                    $"type alias '{alias}' hashes to the current type ID 0x{canonicalTypeId:X16}");
            }
            if (ids.TryGetValue(aliasId, out string? previous))
            {
                throw InvalidAlias(
                    fullName,
                    $"type aliases '{previous}' and '{alias}' hash to the same type ID 0x{aliasId:X16}");
            }
            ids.Add(aliasId, alias);
        }
        return aliases;
    }

    private static void ThrowIfTypeIdCollisions(IReadOnlyList<ScriptModel> models)
    {
        var ownersById = new Dictionary<ulong, string>();
        foreach (ScriptModel model in models)
        {
            Add(model.TypeId, model.FullName, model.FullName);
            foreach (string alias in model.Aliases)
            {
                Add(
                    XxHash64.Hash(Encoding.UTF8.GetBytes(alias)),
                    $"alias '{alias}' for {model.FullName}",
                    model.FullName);
            }
        }

        void Add(ulong typeId, string owner, string scriptName)
        {
            if (!ownersById.TryGetValue(typeId, out string? previous))
            {
                ownersById.Add(typeId, owner);
                return;
            }
            throw InvalidAlias(
                scriptName,
                $"type ID 0x{typeId:X16} is claimed by both {previous} and {owner}");
        }
    }

    private static bool IsValidTypeName(string name)
    {
        if (name.StartsWith("global::", System.StringComparison.Ordinal))
        {
            return false;
        }
        return name.Split('.').All(IsValidIdentifierSegment);
    }

    private static bool IsValidIdentifierSegment(string name)
    {
        if (name.Length == 0)
        {
            return false;
        }

        int index = 0;
        UnicodeCategory first = CharUnicodeInfo.GetUnicodeCategory(name, index);
        if (name[index] != '_' && !IsIdentifierStartCategory(first))
        {
            return false;
        }
        index += char.IsSurrogatePair(name, index) ? 2 : 1;

        while (index < name.Length)
        {
            UnicodeCategory category = CharUnicodeInfo.GetUnicodeCategory(name, index);
            if (name[index] != '_' && !IsIdentifierPartCategory(category))
            {
                return false;
            }
            index += char.IsSurrogatePair(name, index) ? 2 : 1;
        }
        return true;
    }

    private static bool IsIdentifierStartCategory(UnicodeCategory category) =>
        category is UnicodeCategory.UppercaseLetter or
            UnicodeCategory.LowercaseLetter or
            UnicodeCategory.TitlecaseLetter or
            UnicodeCategory.ModifierLetter or
            UnicodeCategory.OtherLetter or
            UnicodeCategory.LetterNumber;

    private static bool IsIdentifierPartCategory(UnicodeCategory category) =>
        IsIdentifierStartCategory(category) ||
        category is UnicodeCategory.NonSpacingMark or
            UnicodeCategory.SpacingCombiningMark or
            UnicodeCategory.DecimalDigitNumber or
            UnicodeCategory.ConnectorPunctuation or
            UnicodeCategory.Format;

    private static WeaverException InvalidAlias(string owner, string message) =>
        new WeaverException(
            $"Acacia.Weaver : error ACACIA011 : RenamedFrom alias on '{owner}' is invalid: {message}");

    private void EmitFacade(ModuleDefinition module, ScriptRuntimeApi api, List<ScriptModel> models)
    {
        string ns = ImportFacadeNaming.Namespace(module.Assembly.Name.Name);
        var facade = new TypeDefinition(
            ns,
            ImportFacadeNaming.TypeName,
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed |
            TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            module.TypeSystem.Object);
        module.Types.Add(facade);

        // One private static factory per script: `static T Factory_i() => new T();`.
        var factories = new List<MethodDefinition>(models.Count);
        for (int i = 0; i < models.Count; i++)
        {
            ScriptModel model = models[i];
            var factory = new MethodDefinition(
                $"__AcaciaImportFactory_{i}",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                model.Type);
            ILProcessor cil = factory.Body.GetILProcessor();
            cil.Emit(OpCodes.Newobj, model.Ctor);
            cil.Emit(OpCodes.Ret);
            facade.Methods.Add(factory);
            factories.Add(factory);
        }

        facade.Methods.Add(BuildRegisterFactoriesManagedOnly(module, api, models, factories));
        facade.Methods.Add(BuildRegisterScriptsForNativeHost(module, api, models, factories));
        facade.Methods.Add(BuildNoOp("RegisterData", module));
        facade.Methods.Add(BuildNoOp("RegisterSerializers", module));
    }

    // Public: RegisterScriptFactoriesManagedOnly() -> the factory loop only,
    // matching ScriptRegistration.RegisterManagedFactories().
    private MethodDefinition BuildRegisterFactoriesManagedOnly(
        ModuleDefinition module, ScriptRuntimeApi api, List<ScriptModel> models, List<MethodDefinition> factories)
    {
        var method = new MethodDefinition(
            "RegisterScriptFactoriesManagedOnly",
            MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        ILProcessor cil = method.Body.GetILProcessor();
        EmitFactoryLoop(api, models, factories, cil);
        cil.Emit(OpCodes.Ret);
        return method;
    }

    // Public: RegisterScriptsForNativeHost() -> factory loop THEN the
    // RegisterScript + attribute loop, matching ScriptRegistration.RegisterAll().
    private MethodDefinition BuildRegisterScriptsForNativeHost(
        ModuleDefinition module, ScriptRuntimeApi api, List<ScriptModel> models, List<MethodDefinition> factories)
    {
        var method = new MethodDefinition(
            "RegisterScriptsForNativeHost",
            MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        ILProcessor cil = method.Body.GetILProcessor();

        EmitFactoryLoop(api, models, factories, cil);

        foreach (ScriptModel model in models)
        {
            cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
            cil.Emit(OpCodes.Ldstr, model.FullName);
            cil.Emit(OpCodes.Ldc_I4, (int)model.CallbackMask);
            cil.Emit(OpCodes.Call, api.RegisterScript);

            if (model.ExecutionOrder != 0)
            {
                cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
                cil.Emit(OpCodes.Ldc_I4, model.ExecutionOrder);
                cil.Emit(OpCodes.Call, api.SetScriptExecutionOrder);
            }

            if (model.DisallowMultiple)
            {
                cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
                cil.Emit(OpCodes.Ldc_I4_1);
                cil.Emit(OpCodes.Call, api.SetScriptDisallowMultiple);
            }

            if (model.RequiredComponents.Count > 0)
            {
                cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
                cil.Emit(OpCodes.Ldc_I4, model.RequiredComponents.Count);
                cil.Emit(OpCodes.Newarr, module.TypeSystem.UInt64);
                for (int i = 0; i < model.RequiredComponents.Count; i++)
                {
                    cil.Emit(OpCodes.Dup);
                    cil.Emit(OpCodes.Ldc_I4, i);
                    cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.RequiredComponents[i]));
                    cil.Emit(OpCodes.Stelem_I8);
                }
                cil.Emit(OpCodes.Call, api.SetScriptRequiredComponents);
            }
        }

        cil.Emit(OpCodes.Ret);
        return method;
    }

    private void EmitFactoryLoop(
        ScriptRuntimeApi api, List<ScriptModel> models, List<MethodDefinition> factories,
        ILProcessor cil)
    {
        for (int i = 0; i < models.Count; i++)
        {
            ScriptModel model = models[i];
            foreach (string alias in model.Aliases)
            {
                EmitFactoryRegistration(
                    api, model, factories[i], alias,
                    api.RegisterManagedScriptFactory, cil);
            }

            var generic = new GenericInstanceMethod(api.RegisterManagedScriptFactoryGeneric);
            generic.GenericArguments.Add(model.Type);
            EmitFactoryRegistration(api, model, factories[i], model.FullName, generic, cil);
        }
    }

    private static void EmitFactoryRegistration(
        ScriptRuntimeApi api,
        ScriptModel model,
        MethodDefinition factory,
        string name,
        MethodReference registerMethod,
        ILProcessor cil)
    {
        cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
        cil.Emit(OpCodes.Ldstr, name);
        cil.Emit(OpCodes.Ldc_I4, (int)model.CallbackMask);

        // `static () => new T()` -> `new Func<T>((object)null, &Factory_i)`.
        cil.Emit(OpCodes.Ldnull);
        cil.Emit(OpCodes.Ldftn, factory);
        cil.Emit(OpCodes.Newobj, api.FuncCtor(model.Type));
        cil.Emit(OpCodes.Call, registerMethod);
    }

    private static MethodDefinition BuildNoOp(string name, ModuleDefinition module)
    {
        var method = new MethodDefinition(
            name,
            MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        method.Body.GetILProcessor().Emit(OpCodes.Ret);
        return method;
    }

    private void EmitGapDiagnostics(
        WeaveContext context, ModuleDefinition module, List<string> skippedNoCtor)
    {
        string assemblyName = module.Assembly.Name.Name;

        foreach (string skipped in skippedNoCtor)
        {
            context.Diagnostics.Add(
                $"Acacia.Weaver : warning ACACIAIMPORT003 : imported assembly '{assemblyName}' " +
                $"script '{skipped}' has no accessible parameterless constructor; it was NOT " +
                "registered and will not be instantiable. Give it a public parameterless constructor " +
                "and rebuild the library.");
        }

        if (ContainsDataAssets(module))
        {
            context.Diagnostics.Add(
                $"Acacia.Weaver : warning ACACIAIMPORT002 : imported assembly '{assemblyName}' contains " +
                "AcaciaData subclasses; data-asset registration is NOT synthesized at import, so those " +
                "data types will not load until the library is rebuilt from source inside an Acacia project.");
        }
    }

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

    private static bool InheritsAcaciaScript(TypeDefinition type)
    {
        TypeReference? baseRef = type.BaseType;
        while (baseRef is not null)
        {
            if (baseRef.Name == AcaciaScriptName)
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

    private static bool ContainsDataAssets(ModuleDefinition module)
    {
        foreach (TypeDefinition type in module.Types)
        {
            if (type.IsClass && !type.IsAbstract && InheritsNamed(type, AcaciaDataName))
            {
                return true;
            }
        }
        return false;
    }

    private static bool InheritsNamed(TypeDefinition type, string baseName)
    {
        TypeReference? baseRef = type.BaseType;
        while (baseRef is not null)
        {
            if (baseRef.Name == baseName)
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

    private static byte ComputeCallbackMask(TypeDefinition type)
    {
        var interfaceNames = new HashSet<string>(System.StringComparer.Ordinal);
        for (TypeDefinition? current = type; current is not null;)
        {
            foreach (InterfaceImplementation impl in current.Interfaces)
            {
                CollectInterfaceNames(impl.InterfaceType, interfaceNames);
            }
            current = current.BaseType?.Resolve();
        }

        byte mask = 0;
        foreach (string name in interfaceNames)
        {
            switch (name)
            {
                case "IStart": mask |= CbStart; break;
                case "IUpdate": mask |= CbUpdate; break;
                case "IFixedUpdate": mask |= CbFixed; break;
                case "ILateUpdate": mask |= CbLate; break;
                case "IOnDestroy": mask |= CbDestroy; break;
                case "IAwake": mask |= CbAwake; break;
                case "IOnEnable": mask |= CbOnEnable; break;
                case "IOnDisable": mask |= CbOnDisable; break;
            }
        }
        return mask;
    }

    private static void CollectInterfaceNames(TypeReference interfaceRef, HashSet<string> accumulator)
    {
        if (!accumulator.Add(interfaceRef.Name))
        {
            return;
        }
        TypeDefinition? definition = interfaceRef.Resolve();
        if (definition is null)
        {
            return;
        }
        foreach (InterfaceImplementation impl in definition.Interfaces)
        {
            CollectInterfaceNames(impl.InterfaceType, accumulator);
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
                bool serialized = field.IsPublic ||
                    field.CustomAttributes.Any(a => a.AttributeType.Name == SerializeFieldAttributeName);
                if (serialized)
                {
                    names.Add(field.Name);
                }
            }
            current = current.BaseType?.Resolve();
            if (current is not null && current.Name == AcaciaScriptName)
            {
                break;
            }
        }
        return names;
    }

    private sealed class ScriptModel
    {
        public ScriptModel(
            TypeDefinition type, MethodDefinition ctor, string fullName, ulong typeId, byte callbackMask,
            int executionOrder, bool disallowMultiple, List<ulong> requiredComponents,
            List<string> aliases)
        {
            Type = type;
            Ctor = ctor;
            FullName = fullName;
            TypeId = typeId;
            CallbackMask = callbackMask;
            ExecutionOrder = executionOrder;
            DisallowMultiple = disallowMultiple;
            RequiredComponents = requiredComponents;
            Aliases = aliases;
        }

        public TypeDefinition Type { get; }
        public MethodDefinition Ctor { get; }
        public string FullName { get; }
        public ulong TypeId { get; }
        public byte CallbackMask { get; }
        public int ExecutionOrder { get; }
        public bool DisallowMultiple { get; }
        public List<ulong> RequiredComponents { get; }
        public List<string> Aliases { get; }
    }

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
                m => !m.HasGenericParameters && m.Parameters.Count == 3);
            RegisterManagedScriptFactory = Import(module, scriptRuntime, "RegisterManagedScriptFactory",
                m => !m.HasGenericParameters && m.Parameters.Count == 4);
            RegisterManagedScriptFactoryGeneric = Import(module, scriptRuntime, "RegisterManagedScriptFactory",
                m => m.HasGenericParameters && m.GenericParameters.Count == 1);
            SetScriptExecutionOrder = Import(module, scriptRuntime, "SetScriptExecutionOrder",
                m => m.Parameters.Count == 2);
            SetScriptRequiredComponents = Import(module, scriptRuntime, "SetScriptRequiredComponents",
                m => m.Parameters.Count == 2);
            SetScriptDisallowMultiple = Import(module, scriptRuntime, "SetScriptDisallowMultiple",
                m => m.Parameters.Count == 2);

            // Reference System.Func`1 through the module's own core-library scope so
            // no new (implementation) assembly reference is introduced.
            _funcOpen = new TypeReference("System", "Func`1", module, module.TypeSystem.CoreLibrary);
            _funcOpen.GenericParameters.Add(new GenericParameter(_funcOpen));
        }

        public MethodReference RegisterScript { get; }
        public MethodReference RegisterManagedScriptFactory { get; }
        public MethodReference RegisterManagedScriptFactoryGeneric { get; }
        public MethodReference SetScriptExecutionOrder { get; }
        public MethodReference SetScriptRequiredComponents { get; }
        public MethodReference SetScriptDisallowMultiple { get; }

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
}
