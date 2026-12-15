using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class ImportFacadePass
{
    private void EmitFacade(ModuleDefinition module, ScriptRuntimeApi api, List<ScriptModel> models)
    {
        string ns = GeneratedTypeNaming.ModuleFacadeNamespace(module.Assembly.Name.Name);
        var facade = new TypeDefinition(
            ns,
            GeneratedTypeNaming.ModuleFacadeTypeName,
            TypeAttributes.Public
                | TypeAttributes.Abstract
                | TypeAttributes.Sealed
                | TypeAttributes.Class
                | TypeAttributes.BeforeFieldInit,
            module.TypeSystem.Object
        );
        module.Types.Add(facade);

        // One private static factory per script: `static T Factory_i() => new T();`.
        var factories = new List<MethodDefinition>(models.Count);
        for (int i = 0; i < models.Count; i++)
        {
            ScriptModel model = models[i];
            var factory = new MethodDefinition(
                $"__AcaciaImportFactory_{i}",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                model.Type
            );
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
        ModuleDefinition module,
        ScriptRuntimeApi api,
        List<ScriptModel> models,
        List<MethodDefinition> factories
    )
    {
        var method = new MethodDefinition(
            "RegisterScriptFactoriesManagedOnly",
            MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        ILProcessor cil = method.Body.GetILProcessor();
        EmitFactoryLoop(api, models, factories, cil);
        cil.Emit(OpCodes.Ret);
        return method;
    }

    // Public: RegisterScriptsForNativeHost() -> factory loop THEN the
    // RegisterScript + attribute loop, matching ScriptRegistration.RegisterAll().
    private MethodDefinition BuildRegisterScriptsForNativeHost(
        ModuleDefinition module,
        ScriptRuntimeApi api,
        List<ScriptModel> models,
        List<MethodDefinition> factories
    )
    {
        var method = new MethodDefinition(
            "RegisterScriptsForNativeHost",
            MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void
        );
        ILProcessor cil = method.Body.GetILProcessor();

        EmitFactoryLoop(api, models, factories, cil);

        foreach (ScriptModel model in models)
        {
            cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
            cil.Emit(OpCodes.Ldc_I8, unchecked((long)FieldlessScriptLayoutId));
            cil.Emit(OpCodes.Ldstr, model.FullName);
            cil.Emit(OpCodes.Ldc_I4, (int)model.CallbackMask);
            cil.Emit(OpCodes.Call, api.RegisterScript);

            if (model.ExecutionOrder != 0)
            {
                cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
                cil.Emit(OpCodes.Ldc_I4, model.ExecutionOrder);
                cil.Emit(OpCodes.Call, api.SetScriptExecutionOrder);
            }

            List<ulong> requiredScripts = model
                .RequiredComponents.Where(required => required.ScriptTypeId.HasValue)
                .Select(required => required.ScriptTypeId!.Value)
                .ToList();
            if (requiredScripts.Count > 0)
            {
                cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
                cil.Emit(OpCodes.Ldc_I4, requiredScripts.Count);
                cil.Emit(OpCodes.Newarr, module.TypeSystem.UInt64);
                for (int i = 0; i < requiredScripts.Count; i++)
                {
                    cil.Emit(OpCodes.Dup);
                    cil.Emit(OpCodes.Ldc_I4, i);
                    cil.Emit(OpCodes.Ldc_I8, unchecked((long)requiredScripts[i]));
                    cil.Emit(OpCodes.Stelem_I8);
                }
                cil.Emit(OpCodes.Call, api.SetScriptRequiredComponents);
            }

            List<string> requiredNative = model
                .RequiredComponents.Where(required => !required.ScriptTypeId.HasValue)
                .Select(required => required.DescriptorKey)
                .ToList();
            if (requiredNative.Count > 0)
            {
                cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
                cil.Emit(OpCodes.Ldc_I4, requiredNative.Count);
                cil.Emit(OpCodes.Newarr, module.TypeSystem.String);
                for (int i = 0; i < requiredNative.Count; i++)
                {
                    cil.Emit(OpCodes.Dup);
                    cil.Emit(OpCodes.Ldc_I4, i);
                    cil.Emit(OpCodes.Ldstr, requiredNative[i]);
                    cil.Emit(OpCodes.Stelem_Ref);
                }
                cil.Emit(OpCodes.Call, api.SetScriptRequiredNativeComponents);
            }
        }

        cil.Emit(OpCodes.Ret);
        return method;
    }

    private void EmitFactoryLoop(
        ScriptRuntimeApi api,
        List<ScriptModel> models,
        List<MethodDefinition> factories,
        ILProcessor cil
    )
    {
        for (int i = 0; i < models.Count; i++)
        {
            ScriptModel model = models[i];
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
        ILProcessor cil
    )
    {
        cil.Emit(OpCodes.Ldc_I8, unchecked((long)model.TypeId));
        cil.Emit(OpCodes.Ldc_I8, unchecked((long)FieldlessScriptLayoutId));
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
            module.TypeSystem.Void
        );
        method.Body.GetILProcessor().Emit(OpCodes.Ret);
        return method;
    }

    internal static void ThrowIfImportedDataAssets(ModuleDefinition module)
    {
        if (!ContainsDataAssets(module))
            return;
        throw new WeaverException(
            $"Acacia.Weaver : error ACACIAIMPORT002 : imported assembly "
                + $"'{module.Assembly.Name.Name}' contains AcaciaDataAsset subclasses. Exact data metadata "
                + "cannot be recovered from generatorless IL; rebuild the library from source inside "
                + "an Acacia project."
        );
    }

    internal static void ThrowIfGeneratedDataFacadeMissing(ModuleDefinition module)
    {
        if (!ContainsDataAssets(module) || !HasGeneratedEcsManifest(module) || ContainsFacade(module))
        {
            return;
        }
        throw new WeaverException(
            $"Acacia.Weaver : error ACACIAIMPORT004 : imported assembly "
                + $"'{module.Assembly.Name.Name}' contains source-generated AcaciaDataAsset metadata but "
                + "does not expose its public AcaciaGeneratedModule facade. The exact generated data "
                + "registration and serializer entry points cannot be called safely; rebuild the "
                + "library from source with the current Acacia source generator."
        );
    }

    private static void EmitShippedMetadata(ModuleDefinition module, IReadOnlyList<ScriptModel> models)
    {
        MethodReference attributeConstructor = ResolveWovenFieldsAttributeConstructor(module);
        MethodReference layoutGetter = ResolveWovenScriptLayoutGetter(module);
        foreach (ScriptModel model in models.OrderBy(model => model.FullName, StringComparer.Ordinal))
        {
            AddFieldlessLayoutOverride(module, model.Type, layoutGetter);
            var attribute = new CustomAttribute(attributeConstructor);
            attribute.ConstructorArguments.Add(new CustomAttributeArgument(module.TypeSystem.UInt64, model.TypeId));
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(module.TypeSystem.UInt64, FieldlessScriptLayoutId)
            );
            attribute.ConstructorArguments.Add(new CustomAttributeArgument(module.TypeSystem.String, string.Empty));
            model.Type.CustomAttributes.Add(attribute);
        }

        AddLiteralManifest(module, "Acacia.Generated", "EcsFieldManifest", "Json", BuildImportedEcsManifest(models));
        AddLiteralManifest(
            module,
            "Acacia.Generated",
            "BehaviorManifest",
            "Json",
            BuildImportedBehaviorManifest(models)
        );
        AddLiteralManifest(
            module,
            "Acacia.Generated",
            "DataAssetManifest",
            "Json",
            $"{{\"schemaVersion\":{ImportedManifestSchema},\"types\":[]}}"
        );
        AddLiteralManifest(
            module,
            "Acacia.Generated",
            "BehaviorTaskManifest",
            "Json",
            $"{{\"schemaVersion\":{ShippedMetadataCompiler.BehaviorTaskManifestSchemaVersion},"
                + "\"tasks\":[],\"leaves\":[]}"
        );
        AddLiteralManifest(
            module,
            "Acacia.Generated",
            "ZoneSchemaManifest",
            "Json",
            $"{{\"schemaVersion\":{ImportedManifestSchema},\"schemas\":[]}}"
        );
        AddLiteralManifest(
            module,
            "Acacia.Engine",
            "GeneratedDescriptorManifest",
            "DescriptorManifestJsonLiteral",
            BuildImportedDescriptorManifest(models)
        );
    }

    private static MethodReference ResolveWovenFieldsAttributeConstructor(ModuleDefinition module)
    {
        TypeDefinition scriptRuntime = ResolveScriptRuntime(module);
        TypeDefinition attribute = scriptRuntime.Module.GetType(ManagedTypeNames.AcaciaWovenFieldsAttribute)
            ?? throw new WeaverException("the referenced engine does not define AcaciaWovenFieldsAttribute.");
        MethodDefinition constructor = attribute.Methods.SingleOrDefault(method =>
            method.IsConstructor
            && !method.IsStatic
            && method.Parameters.Count == 3
            && method.Parameters[0].ParameterType.MetadataType == MetadataType.UInt64
            && method.Parameters[1].ParameterType.MetadataType == MetadataType.UInt64
            && method.Parameters[2].ParameterType.MetadataType == MetadataType.String
        ) ?? throw new WeaverException("the referenced engine has no current AcaciaWovenFieldsAttribute constructor.");
        return module.ImportReference(constructor);
    }

    private static MethodReference ResolveWovenScriptLayoutGetter(ModuleDefinition module)
    {
        TypeDefinition scriptRuntime = ResolveScriptRuntime(module);
        TypeDefinition script = scriptRuntime.Module.GetType(ManagedTypeNames.AcaciaScript)
            ?? throw new WeaverException("the referenced engine does not define AcaciaScript.");
        MethodDefinition getter = script.Methods.SingleOrDefault(method =>
            method.Name == "get_WovenScriptLayoutId"
            && method.Parameters.Count == 0
            && method.ReturnType.MetadataType == MetadataType.UInt64
            && method.IsVirtual
            && method.IsFamily
        ) ?? throw new WeaverException("the referenced engine has no current WovenScriptLayoutId getter.");
        return module.ImportReference(getter);
    }

    private static void AddFieldlessLayoutOverride(
        ModuleDefinition module,
        TypeDefinition type,
        MethodReference baseGetter
    )
    {
        if (type.Methods.Any(method => method.Name == baseGetter.Name && method.Parameters.Count == 0))
        {
            throw new WeaverException($"type '{type.FullName}' collides with Weaver-owned layout metadata.");
        }
        var getter = new MethodDefinition(
            baseGetter.Name,
            MethodAttributes.Family
                | MethodAttributes.Virtual
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName,
            module.TypeSystem.UInt64
        );
        getter.Overrides.Add(baseGetter);
        ILProcessor il = getter.Body.GetILProcessor();
        il.Emit(OpCodes.Ldc_I8, unchecked((long)FieldlessScriptLayoutId));
        il.Emit(OpCodes.Ret);
        type.Methods.Add(getter);
    }

    private static void AddLiteralManifest(
        ModuleDefinition module,
        string typeNamespace,
        string typeName,
        string fieldName,
        string json
    )
    {
        if (module.GetType(typeNamespace + "." + typeName) is not null)
            throw new WeaverException($"imported assembly already defines {typeNamespace}.{typeName}.");
        var type = new TypeDefinition(
            typeNamespace,
            typeName,
            TypeAttributes.Class | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object
        );
        type.Fields.Add(
            new FieldDefinition(
                fieldName,
                FieldAttributes.Assembly
                    | FieldAttributes.Static
                    | FieldAttributes.Literal
                    | FieldAttributes.HasDefault,
                module.TypeSystem.String
            )
            {
                Constant = json,
            }
        );
        module.Types.Add(type);
    }
}
