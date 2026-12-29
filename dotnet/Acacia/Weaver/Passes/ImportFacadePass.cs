using System.Text;
using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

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
/// exactly (<see cref="GeneratedTypeNaming"/>). The entry assembly's source
/// generator then discovers and drives this facade identically to a source-built
/// library, with no reflection and no per-assembly <c>internal</c> access.
/// </para>
/// <para>
/// <c>RegisterData()</c> and <c>RegisterSerializers()</c> are empty because
/// generatorless data/serializer metadata cannot be reconstructed safely.
/// Serialized scripts and data assets fail before any facade or marker is emitted;
/// fieldless scripts receive complete literal shipped metadata.
/// </para>
/// <para>
/// Import-weaving rewrites the assembly and therefore invalidates any strong-name
/// signature it carried. This is accepted: signed game packages are rare, and a
/// woven copy (never the original) is what ships.
/// </para>
/// </remarks>
public sealed partial class ImportFacadePass : IWeaverPass
{
    private static readonly ulong FieldlessScriptLayoutId = ShippedMetadataCanonicalizer.FieldlessScriptLayoutId;
    private static readonly string SystemAssemblyName = typeof(NonSerializedAttribute).Assembly.GetName().Name!;
    private const string EngineAssemblyName = "Acacia.Engine";
    private const string EditorAssemblyName = "Acacia.Editor";
    private const string ScriptRuntimeFullName = ManagedTypeNames.ScriptRuntime;
    private const string AcaciaScriptFullName = ManagedTypeNames.AcaciaScript;
    private const string AcaciaDataAssetFullName = ManagedTypeNames.AcaciaDataAsset;
    private const string SerializeFieldAttributeFullName = ManagedTypeNames.SerializeFieldAttribute;
    private const string ExecutionOrderAttributeFullName = ManagedTypeNames.ExecutionOrderAttribute;
    private const string RequireComponentAttributeFullName = ManagedTypeNames.RequireComponentAttribute;

    public string Name => "import-facade";

    /// <summary>
    /// True if <paramref name="module"/> already carries a public
    /// <c>AcaciaGeneratedModule</c> facade under <c>Acacia.Generated.Modules.*</c>
    /// (a source-built assembly). Such an assembly needs no import weave.
    /// </summary>
    public static bool ContainsFacade(ModuleDefinition module)
    {
        foreach (TypeDefinition type in EnumerateTypes(module.Types))
        {
            if (
                type.Name == GeneratedTypeNaming.ModuleFacadeTypeName
                && type.IsPublic
                && type.Namespace.StartsWith(
                    GeneratedTypeNaming.ModuleFacadeRootNamespace + ".",
                    System.StringComparison.Ordinal
                )
            )
            {
                return true;
            }
        }
        return false;
    }

    public static bool HasGeneratedEcsManifest(ModuleDefinition module)
    {
        TypeDefinition? manifest = module.GetType("Acacia.Generated.EcsFieldManifest");
        return manifest is not null
            && manifest.Fields.Any(field => field.Name == "Json" && field.IsLiteral && field.Constant is string);
    }

    /// <summary>
    /// True if <paramref name="module"/> references the engine implementation
    /// assembly (the only assemblies that can carry <c>AcaciaScript</c>
    /// subclasses). Mirrors the generator's <c>AssemblyReferencesEngine</c>.
    /// </summary>
    public static bool ReferencesEngine(ModuleDefinition module) =>
        module.AssemblyReferences.Any(reference => reference.Name == EngineAssemblyName);

    /// <summary>The engine assembly itself, which is woven by a different path.</summary>
    public static bool IsEngineAssembly(ModuleDefinition module) => module.Assembly.Name.Name == EngineAssemblyName;

    /// <summary>The first-party editor assembly, which is never import-woven as a game library.</summary>
    public static bool IsEditorAssembly(ModuleDefinition module) => module.Assembly.Name.Name == EditorAssemblyName;

    /// <summary>
    /// The concrete, non-generic <c>AcaciaScript</c> subclasses in
    /// <paramref name="module"/>, including nested types and sorted by full name
    /// for deterministic output.
    /// </summary>
    public static IReadOnlyList<TypeDefinition> EnumerateScripts(ModuleDefinition module)
    {
        var scripts = new List<TypeDefinition>();
        foreach (TypeDefinition type in EnumerateTypes(module.Types))
        {
            if (
                type.IsClass
                && !type.IsAbstract
                && !type.IsInterface
                && !type.HasGenericParameters
                && InheritsAcaciaScript(type)
            )
            {
                scripts.Add(type);
            }
        }
        scripts.Sort((a, b) => string.CompareOrdinal(a.FullName, b.FullName));
        return scripts;
    }

    public bool Apply(WeaveContext context)
    {
        ModuleDefinition module = context.Module;
        ThrowIfGeneratedDataFacadeMissing(module);

        var scripts = EnumerateScripts(module);
        if (scripts.Count == 0)
        {
            if (!HasGeneratedEcsManifest(module))
                ThrowIfImportedDataAssets(module);
            return false;
        }

        // Validation must precede the existing-facade fast path. Otherwise an
        // unmarked script-bearing DLL could carry a synthesized/source-generated
        // facade and bypass the import safety checks entirely.
        ThrowIfUnsupportedSerializedFields(module, scripts);
        ThrowIfImportedDataAssets(module);

        // A source-built assembly already has the facade; never emit a second.
        // Fieldless assemblies still reach the marker pass, so the batch can
        // safely retarget and cache the validated copy.
        bool containsFacade = ContainsFacade(module);
        if (containsFacade && HasGeneratedEcsManifest(module))
            return false;

        TypeDefinition scriptRuntime = ResolveScriptRuntime(module);
        var api = new ScriptRuntimeApi(module, scriptRuntime);

        var models = new List<ScriptModel>();
        var skippedNoCtor = new List<string>();
        foreach (TypeDefinition script in scripts)
        {
            if (!IsFactoryAccessibleType(script))
            {
                skippedNoCtor.Add(script.FullName);
                continue;
            }
            MethodDefinition? ctor = script.Methods.FirstOrDefault(method =>
                method.IsConstructor
                && !method.IsStatic
                && method.Parameters.Count == 0
                && (method.IsPublic || method.IsAssembly || method.IsFamilyOrAssembly)
            );
            if (ctor is null)
            {
                skippedNoCtor.Add(script.FullName);
                continue;
            }
            models.Add(BuildModel(script, ctor));
        }

        ThrowIfTypeIdCollisions(models);

        if (skippedNoCtor.Count != 0)
        {
            throw new WeaverException(
                $"Acacia.Weaver : error ACACIAIMPORT003 : imported assembly "
                    + $"'{module.Assembly.Name.Name}' contains scripts without accessible parameterless "
                    + "constructors: "
                    + string.Join(", ", skippedNoCtor.Order(StringComparer.Ordinal))
                    + "."
            );
        }

        if (!containsFacade)
            EmitFacade(module, api, models);
        EmitShippedMetadata(module, models);
        return true;
    }

    private static bool IsFactoryAccessibleType(TypeDefinition type)
    {
        for (TypeDefinition? current = type; current is not null; current = current.DeclaringType)
        {
            if (!current.IsNested)
                continue;
            if (!current.IsNestedPublic && !current.IsNestedAssembly && !current.IsNestedFamilyOrAssembly)
            {
                return false;
            }
        }
        return true;
    }

    private static ScriptModel BuildModel(TypeDefinition script, MethodDefinition ctor)
    {
        // The generator hashes the fully-qualified, dot-separated source name
        // and uses that same string as the runtime identity. Cecil separates
        // nested definitions with '/', so normalize them to the generator form.
        string fullName = script.FullName.Replace('/', '.');
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));
        ushort mask = ComputeCallbackMask(script);

        int executionOrder = 0;
        foreach (CustomAttribute attr in script.CustomAttributes)
        {
            if (
                IsEngineType(attr.AttributeType, ExecutionOrderAttributeFullName)
                && attr.ConstructorArguments.Count == 1
                && attr.ConstructorArguments[0].Value is int order
            )
            {
                executionOrder = order;
            }
        }

        return new ScriptModel(
            script,
            ctor,
            fullName,
            typeId,
            mask,
            executionOrder,
            ReadRequiredComponents(script),
            ScriptDimension(script)
        );
    }

    // [RequireComponent] on the script and on every base class above it, since
    // the attribute is inherited, once per descriptor key. A required script
    // carries the type id it registers under, the same as the generator gives
    // it; a native component is named by its descriptor key alone.
    private static List<RequiredComponent> ReadRequiredComponents(TypeDefinition script)
    {
        var required = new List<RequiredComponent>();
        var keys = new HashSet<string>(StringComparer.Ordinal);
        for (TypeDefinition? current = script; current is not null; current = ResolveGameBase(current))
        {
            foreach (CustomAttribute attr in current.CustomAttributes)
            {
                if (
                    !IsEngineType(attr.AttributeType, RequireComponentAttributeFullName)
                    || attr.ConstructorArguments.Count != 1
                    || attr.ConstructorArguments[0].Value is not TypeReference requiredType
                )
                {
                    continue;
                }
                string requiredName = requiredType.FullName.Replace('/', '.');
                TypeDefinition? resolved = TryResolve(requiredType);
                bool isScript = resolved is not null && InheritsEngineType(resolved, ManagedTypeNames.AcaciaScript);
                bool isEngineComponent =
                    resolved?.Module.Assembly.Name.Name == EngineAssemblyName
                    || requiredType.Scope.Name == EngineAssemblyName;
                string key = isScript
                    ? "script://GameAssembly/" + requiredName
                    : ComponentDescriptorKeys.DescriptorKeyForComponent(requiredType.Name, isEngineComponent);
                if (!keys.Add(key))
                    continue;
                required.Add(
                    new RequiredComponent(key, isScript ? XxHash64.Hash(Encoding.UTF8.GetBytes(requiredName)) : null)
                );
            }
        }
        return required;
    }

    // The base class of `type` while it is still game code; the engine's own
    // script bases carry no requirements.
    private static TypeDefinition? ResolveGameBase(TypeDefinition type)
    {
        TypeDefinition? baseType = type.BaseType is null ? null : TryResolve(type.BaseType);
        return baseType is null || baseType.Module.Assembly.Name.Name == EngineAssemblyName ? null : baseType;
    }

    private static TypeDefinition? TryResolve(TypeReference type)
    {
        try
        {
            return type.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }

    private static string ScriptDimension(TypeDefinition script)
    {
        if (InheritsEngineType(script, ManagedTypeNames.AcaciaScript2D))
            return "2d";
        if (InheritsEngineType(script, ManagedTypeNames.AcaciaScript3D))
            return "3d";
        return "general";
    }

    private static void ThrowIfTypeIdCollisions(IReadOnlyList<ScriptModel> models)
    {
        var ownersById = new Dictionary<ulong, string>();
        foreach (ScriptModel model in models)
        {
            if (!ownersById.TryAdd(model.TypeId, model.FullName))
            {
                throw new WeaverException(
                    string.Format(
                        System.Globalization.CultureInfo.InvariantCulture,
                        "script type ID 0x{0:X16} is claimed by both {1} and {2}.",
                        model.TypeId,
                        ownersById[model.TypeId],
                        model.FullName
                    )
                );
            }
        }
    }
}
