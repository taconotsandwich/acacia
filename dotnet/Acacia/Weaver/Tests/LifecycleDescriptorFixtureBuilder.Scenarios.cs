using Acacia.Engine;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Tests;

internal static partial class LifecycleDescriptorFixtureBuilder
{
    private static readonly (string Name, OpCode Opcode, bool Store, bool Typed)[]
        ArrayOpcodeCases =
        {
            ("LdelemIScript", OpCodes.Ldelem_I, false, false),
            ("LdelemI1Script", OpCodes.Ldelem_I1, false, false),
            ("LdelemI2Script", OpCodes.Ldelem_I2, false, false),
            ("LdelemI4Script", OpCodes.Ldelem_I4, false, false),
            ("LdelemI8Script", OpCodes.Ldelem_I8, false, false),
            ("LdelemU1Script", OpCodes.Ldelem_U1, false, false),
            ("LdelemU2Script", OpCodes.Ldelem_U2, false, false),
            ("LdelemU4Script", OpCodes.Ldelem_U4, false, false),
            ("LdelemR4Script", OpCodes.Ldelem_R4, false, false),
            ("LdelemR8Script", OpCodes.Ldelem_R8, false, false),
            ("LdelemRefScript", OpCodes.Ldelem_Ref, false, false),
            ("LdelemAnyScript", OpCodes.Ldelem_Any, false, true),
            ("LdelemaScript", OpCodes.Ldelema, false, true),
            ("StelemIScript", OpCodes.Stelem_I, true, false),
            ("StelemI1Script", OpCodes.Stelem_I1, true, false),
            ("StelemI2Script", OpCodes.Stelem_I2, true, false),
            ("StelemI4Script", OpCodes.Stelem_I4, true, false),
            ("StelemI8Script", OpCodes.Stelem_I8, true, false),
            ("StelemR4Script", OpCodes.Stelem_R4, true, false),
            ("StelemR8Script", OpCodes.Stelem_R8, true, false),
            ("StelemRefScript", OpCodes.Stelem_Ref, true, false),
            ("StelemAnyScript", OpCodes.Stelem_Any, true, true),
        };

    internal static IReadOnlyList<string> ArrayOpcodeScriptNames { get; } =
        ArrayOpcodeCases.Select(item => item.Name).ToArray();

    private static void AddArrayOpcodeScripts(ModuleDefinition module)
    {
        foreach ((string name, OpCode opcode, bool store, bool typed) in ArrayOpcodeCases)
        {
            TypeDefinition script = AddScript(module, name);
            MethodDefinition callback = AddCallback(module, script, typeof(IUpdate), "Update");
            ILProcessor il = callback.Body.GetILProcessor();
            il.Emit(OpCodes.Ldnull);
            il.Emit(OpCodes.Ldc_I4_0);
            if (store)
                EmitArrayValue(il, opcode);
            if (typed)
                il.Emit(opcode, module.TypeSystem.Int32);
            else
                il.Emit(opcode);
            if (!store)
                il.Emit(OpCodes.Pop);
            il.Emit(OpCodes.Ret);
        }
    }

    private static void EmitArrayValue(ILProcessor il, OpCode opcode)
    {
        if (opcode.Code == Code.Stelem_Ref)
            il.Emit(OpCodes.Ldnull);
        else if (opcode.Code == Code.Stelem_I8)
            il.Emit(OpCodes.Ldc_I8, 0L);
        else if (opcode.Code == Code.Stelem_R4)
            il.Emit(OpCodes.Ldc_R4, 0F);
        else if (opcode.Code == Code.Stelem_R8)
            il.Emit(OpCodes.Ldc_R8, 0D);
        else
            il.Emit(OpCodes.Ldc_I4_0);
    }

    private static void AddBaseHierarchyScripts(ModuleDefinition module)
    {
        TypeDefinition sharedBase = AddCustomScriptType(
            module,
            "SharedBaseScript",
            module.ImportReference(typeof(AcaciaScript)),
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Abstract);
        var counter = new FieldDefinition("_counter", FieldAttributes.Private, module.TypeSystem.Int32);
        sharedBase.Fields.Add(counter);
        EmitIncrement(AddCallback(module, sharedBase, typeof(IUpdate), "Update"), counter);

        AddCustomScriptType(
            module,
            "SharedLeftScript",
            sharedBase,
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Sealed);
        AddCustomScriptType(
            module,
            "SharedRightScript",
            sharedBase,
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Sealed);
    }

    private static void AddAmbiguousVirtualDispatchScripts(ModuleDefinition module)
    {
        TypeDefinition baseScript = AddCustomScriptType(
            module,
            "VirtualReceiverBaseScript",
            module.ImportReference(typeof(AcaciaScript)),
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Abstract);
        MethodDefinition virtualMethod = AddMethod(
            baseScript,
            "VirtualProbe",
            MethodAttributes.Public | MethodAttributes.Virtual | MethodAttributes.NewSlot);
        virtualMethod.Body.GetILProcessor().Emit(OpCodes.Ret);

        TypeDefinition overrideScript = AddCustomScriptType(
            module,
            "VirtualReceiverOverrideScript",
            baseScript,
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Sealed);
        MethodDefinition overrideMethod = AddMethod(
            overrideScript,
            "VirtualProbe",
            MethodAttributes.Public | MethodAttributes.Virtual);
        ILProcessor overrideIl = overrideMethod.Body.GetILProcessor();
        overrideIl.Emit(OpCodes.Call, module.ImportReference(
            typeof(Time).GetProperty(nameof(Time.DeltaTime))!.GetMethod!));
        overrideIl.Emit(OpCodes.Pop);
        overrideIl.Emit(OpCodes.Ret);

        TypeDefinition callerScript = AddCustomScriptType(
            module,
            "AmbiguousVirtualReceiverScript",
            baseScript,
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Sealed);
        var receiver = new FieldDefinition(
            "_receiver",
            FieldAttributes.Private,
            baseScript);
        callerScript.Fields.Add(receiver);
        InitializeReceiver(callerScript, overrideScript, receiver);

        MethodDefinition update = AddCallback(
            module,
            callerScript,
            typeof(IUpdate),
            "Update");
        ILProcessor updateIl = update.Body.GetILProcessor();
        updateIl.Emit(OpCodes.Ldarg_0);
        updateIl.Emit(OpCodes.Ldfld, receiver);
        updateIl.Emit(OpCodes.Callvirt, virtualMethod);
        updateIl.Emit(OpCodes.Ret);
    }

    private static void InitializeReceiver(
        TypeDefinition callerScript,
        TypeDefinition receiverType,
        FieldReference receiverField)
    {
        MethodDefinition callerConstructor = callerScript.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0);
        MethodDefinition receiverConstructor = receiverType.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0);
        ILProcessor il = callerConstructor.Body.GetILProcessor();
        Instruction ret = callerConstructor.Body.Instructions.Last();
        il.InsertBefore(ret, il.Create(OpCodes.Ldarg_0));
        il.InsertBefore(ret, il.Create(OpCodes.Newobj, receiverConstructor));
        il.InsertBefore(ret, il.Create(OpCodes.Stfld, receiverField));
    }

    private static TypeDefinition AddCustomScriptType(
        ModuleDefinition module,
        string name,
        TypeReference baseType,
        TypeAttributes attributes)
    {
        var script = new TypeDefinition(Namespace, name, attributes, baseType);
        MethodReference baseConstructor = ResolveBaseConstructor(module, baseType);
        var constructor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        ILProcessor il = constructor.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, baseConstructor);
        il.Emit(OpCodes.Ret);
        script.Methods.Add(constructor);
        module.Types.Add(script);
        return script;
    }

    private static MethodReference ResolveBaseConstructor(
        ModuleDefinition module,
        TypeReference baseType)
    {
        if (baseType is TypeDefinition definition &&
            definition.Methods.SingleOrDefault(method =>
                method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0)
                is MethodDefinition constructor)
        {
            return module.ImportReference(constructor);
        }

        System.Reflection.ConstructorInfo engineConstructor = typeof(AcaciaScript).GetConstructor(
            System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic,
            binder: null,
            Type.EmptyTypes,
            modifiers: null)!;
        return module.ImportReference(engineConstructor);
    }
}
