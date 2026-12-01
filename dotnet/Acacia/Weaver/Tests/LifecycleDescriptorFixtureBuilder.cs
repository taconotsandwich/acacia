using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Shared;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Tests;

internal readonly record struct EmittedLifecycleDescriptor(
    ulong TypeId,
    ushort CallbackBit,
    byte AccessMode,
    IReadOnlyList<ulong> ManagedStateTypeIds)
{
    internal bool HasManagedStateDomain => ManagedStateTypeIds.Count != 0;
}

internal static partial class LifecycleDescriptorFixtureBuilder
{
    private const string Namespace = "Acacia.Weaver.LifecycleFixtures";

    internal static IReadOnlyList<string> ReferencePaths => new[]
    {
        Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
        Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll"),
    };

    internal static string Stage()
    {
        string directory = Directory.CreateTempSubdirectory("acacia-lifecycle-").FullName;
        string target = Path.Combine(directory, "LifecycleFixtures.dll");
        File.Copy(Path.Combine(AppContext.BaseDirectory, "TestFixtures.dll"), target);
        using var assembly = AssemblyDefinition.ReadAssembly(
            target,
            new ReaderParameters { InMemory = true });
        AddRuntimeSurface(assembly.MainModule);
        AddPureScript(assembly.MainModule);
        AddOpaqueScript(assembly.MainModule);
        AddStateMachineScript(assembly.MainModule, "AsyncScript", async: true);
        AddStateMachineScript(assembly.MainModule, "IteratorScript", async: false);
        AddForeignFieldScript(assembly.MainModule);
        AddArrayOpcodeScripts(assembly.MainModule);
        AddBaseHierarchyScripts(assembly.MainModule);
        AddAmbiguousVirtualDispatchScripts(assembly.MainModule);
        assembly.Write(target);
        return target;
    }

    internal static ulong TypeId(string name) =>
        XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes($"{Namespace}.{name}"));

    internal static IReadOnlyList<EmittedLifecycleDescriptor> ReadDescriptors(string path)
    {
        using var assembly = AssemblyDefinition.ReadAssembly(path);
        TypeDefinition facade = assembly.MainModule.GetTypes().Single(type =>
            type.Name == GeneratedTypeNaming.ModuleFacadeTypeName);
        MethodDefinition registration = facade.Methods.Single(method =>
            method.Name == "RegisterScriptsForNativeHost");
        var result = new List<EmittedLifecycleDescriptor>();
        IList<Instruction> instructions = registration.Body.Instructions;
        for (int index = 0; index < instructions.Count; index++)
        {
            if (instructions[index].Operand is not MethodReference called ||
                called.Name != "SetScriptLifecycleDescriptor")
            {
                continue;
            }

            int previousCall = index - 1;
            while (previousCall >= 0 &&
                   instructions[previousCall].OpCode.Code is not Code.Call and not Code.Callvirt)
            {
                previousCall--;
            }
            int start = previousCall + 1;
            ulong typeId = unchecked((ulong)(long)instructions[start].Operand);
            ushort callback = checked((ushort)(int)instructions[start + 1].Operand);
            byte mode = checked((byte)(int)instructions[start + 2].Operand);
            var writeValues = new List<ulong>();
            for (int cursor = start + 3; cursor < index; cursor++)
            {
                if (instructions[cursor].OpCode.Code == Code.Ldc_I8)
                    writeValues.Add(unchecked((ulong)(long)instructions[cursor].Operand));
            }
            var managedStateTypeIds = new List<ulong>();
            for (int cursor = 0; cursor + 1 < writeValues.Count; cursor += 2)
            {
                if (writeValues[cursor] == LifecycleDescriptorModel.ManagedScriptStateDomain)
                    managedStateTypeIds.Add(writeValues[cursor + 1]);
            }
            result.Add(new EmittedLifecycleDescriptor(
                typeId,
                callback,
                mode,
                managedStateTypeIds));
        }
        return result;
    }

    private static void AddRuntimeSurface(ModuleDefinition module)
    {
        var runtime = new TypeDefinition(
            "Acacia.Engine",
            "ScriptRuntime",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        var method = new MethodDefinition(
            "SetScriptLifecycleDescriptor",
            MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        method.Parameters.Add(new ParameterDefinition(module.TypeSystem.UInt64));
        method.Parameters.Add(new ParameterDefinition(module.TypeSystem.UInt16));
        method.Parameters.Add(new ParameterDefinition(module.TypeSystem.Byte));
        method.Parameters.Add(new ParameterDefinition(new ArrayType(module.TypeSystem.UInt64)));
        method.Parameters.Add(new ParameterDefinition(new ArrayType(module.TypeSystem.UInt64)));
        method.Body.GetILProcessor().Emit(OpCodes.Ret);
        runtime.Methods.Add(method);
        module.Types.Add(runtime);
    }

    private static void AddPureScript(ModuleDefinition module)
    {
        TypeDefinition script = AddScript(module, "PureScript");
        var counter = new FieldDefinition("_counter", FieldAttributes.Private, module.TypeSystem.Int32);
        var frozen = new FieldDefinition(
            "Frozen",
            FieldAttributes.Private | FieldAttributes.Static | FieldAttributes.InitOnly,
            module.TypeSystem.Int32);
        script.Fields.Add(counter);
        script.Fields.Add(frozen);

        MethodDefinition helper = AddMethod(script, "PureHelper", MethodAttributes.Private);
        EmitIncrement(helper, counter);

        MethodDefinition awake = AddCallback(module, script, typeof(IAwake), "Awake");
        EmitIncrement(awake, counter);

        MethodDefinition start = AddCallback(module, script, typeof(IStart), "Start");
        start.Body.GetILProcessor().Emit(OpCodes.Ldarg_0);
        start.Body.GetILProcessor().Emit(OpCodes.Call, helper);
        start.Body.GetILProcessor().Emit(OpCodes.Ret);

        MethodDefinition update = AddCallback(module, script, typeof(IUpdate), "Update");
        ILProcessor updateIl = update.Body.GetILProcessor();
        updateIl.Emit(OpCodes.Newobj, module.ImportReference(
            typeof(object).GetConstructor(Type.EmptyTypes)!));
        updateIl.Emit(OpCodes.Pop);
        updateIl.Emit(OpCodes.Ret);

        MethodDefinition fixedUpdate = AddCallback(
            module,
            script,
            typeof(IFixedUpdate),
            "FixedUpdate");
        ILProcessor fixedIl = fixedUpdate.Body.GetILProcessor();
        fixedIl.Emit(OpCodes.Ldc_I4_M1);
        fixedIl.Emit(OpCodes.Call, module.ImportReference(
            typeof(Math).GetMethod(nameof(Math.Abs), new[] { typeof(int) })!));
        fixedIl.Emit(OpCodes.Pop);
        fixedIl.Emit(OpCodes.Ret);

        MethodDefinition late = AddCallback(module, script, typeof(ILateUpdate), "LateUpdate");
        late.Body.GetILProcessor().Emit(OpCodes.Ldsfld, frozen);
        late.Body.GetILProcessor().Emit(OpCodes.Pop);
        late.Body.GetILProcessor().Emit(OpCodes.Ret);

        AddEmptyCallback(module, script, typeof(IOnEnable), "OnEnable");

        MethodDefinition disable = AddCallback(module, script, typeof(IOnDisable), "OnDisable");
        ILProcessor disableIl = disable.Body.GetILProcessor();
        disableIl.Emit(OpCodes.Ldstr, "a");
        disableIl.Emit(OpCodes.Ldstr, "b");
        disableIl.Emit(OpCodes.Call, module.ImportReference(
            typeof(string).GetMethod(nameof(string.Concat), new[] { typeof(string), typeof(string) })!));
        disableIl.Emit(OpCodes.Pop);
        disableIl.Emit(OpCodes.Ret);

        AddEmptyCallback(module, script, typeof(IOnDestroy), "OnDestroy");

        // Bodies as pure as they get: these three are exclusive because the
        // callback table says so, never because their IL forced it.
        AddEmptyCallback(module, script, typeof(IOnApplicationQuit), "OnApplicationQuit");
        AddEmptyCallback(
            module,
            script,
            typeof(IOnApplicationFocusGained),
            "OnApplicationFocusGained");
        AddEmptyCallback(
            module,
            script,
            typeof(IOnApplicationFocusLost),
            "OnApplicationFocusLost");
    }

    private static void AddOpaqueScript(ModuleDefinition module)
    {
        TypeDefinition script = AddScript(module, "OpaqueScript");
        var shared = new FieldDefinition(
            "Shared",
            FieldAttributes.Private | FieldAttributes.Static,
            module.TypeSystem.Int32);
        script.Fields.Add(shared);

        MethodDefinition native = new(
            "NativeProbe",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.PInvokeImpl,
            module.TypeSystem.Int32);
        var nativeModule = new ModuleReference("libc");
        module.ModuleReferences.Add(nativeModule);
        native.PInvokeInfo = new PInvokeInfo(PInvokeAttributes.CallConvCdecl, "getpid", nativeModule);
        script.Methods.Add(native);

        MethodDefinition transitive = AddMethod(script, "TouchesEngine", MethodAttributes.Private);
        ILProcessor transitiveIl = transitive.Body.GetILProcessor();
        transitiveIl.Emit(OpCodes.Call, module.ImportReference(
            typeof(Time).GetProperty(nameof(Time.DeltaTime))!.GetMethod!));
        transitiveIl.Emit(OpCodes.Pop);
        transitiveIl.Emit(OpCodes.Ret);

        EmitExternalCall(AddCallback(module, script, typeof(IAwake), "Awake"),
            module.ImportReference(typeof(Guid).GetMethod(nameof(Guid.NewGuid), Type.EmptyTypes)!));
        EmitExternalCall(AddCallback(module, script, typeof(IStart), "Start"),
            module.ImportReference(typeof(Task).GetProperty(nameof(Task.CompletedTask))!.GetMethod!));

        MethodDefinition update = AddCallback(module, script, typeof(IUpdate), "Update");
        MethodDefinition target = AddMethod(
            script,
            "DelegateTarget",
            MethodAttributes.Private | MethodAttributes.Static);
        target.Body.GetILProcessor().Emit(OpCodes.Ret);
        ILProcessor updateIl = update.Body.GetILProcessor();
        updateIl.Emit(OpCodes.Ldnull);
        updateIl.Emit(OpCodes.Ldftn, target);
        updateIl.Emit(OpCodes.Newobj, module.ImportReference(
            typeof(Action).GetConstructor(new[] { typeof(object), typeof(IntPtr) })!));
        updateIl.Emit(OpCodes.Pop);
        updateIl.Emit(OpCodes.Ret);

        MethodDefinition fixedUpdate = AddCallback(
            module,
            script,
            typeof(IFixedUpdate),
            "FixedUpdate");
        ILProcessor fixedIl = fixedUpdate.Body.GetILProcessor();
        fixedIl.Emit(OpCodes.Ldtoken, script);
        fixedIl.Emit(OpCodes.Call, module.ImportReference(
            typeof(Type).GetMethod(nameof(Type.GetTypeFromHandle))!));
        fixedIl.Emit(OpCodes.Pop);
        fixedIl.Emit(OpCodes.Ret);

        EmitExternalCall(AddCallback(module, script, typeof(ILateUpdate), "LateUpdate"),
            module.ImportReference(typeof(Thread).GetMethod(nameof(Thread.Yield))!));

        MethodDefinition enable = AddCallback(module, script, typeof(IOnEnable), "OnEnable");
        ILProcessor enableIl = enable.Body.GetILProcessor();
        enableIl.Emit(OpCodes.Ldsfld, shared);
        enableIl.Emit(OpCodes.Ldc_I4_1);
        enableIl.Emit(OpCodes.Add);
        enableIl.Emit(OpCodes.Stsfld, shared);
        enableIl.Emit(OpCodes.Ret);

        MethodDefinition disable = AddCallback(module, script, typeof(IOnDisable), "OnDisable");
        disable.Body.GetILProcessor().Emit(OpCodes.Call, native);
        disable.Body.GetILProcessor().Emit(OpCodes.Pop);
        disable.Body.GetILProcessor().Emit(OpCodes.Ret);

        MethodDefinition destroy = AddCallback(module, script, typeof(IOnDestroy), "OnDestroy");
        destroy.Body.GetILProcessor().Emit(OpCodes.Ldarg_0);
        destroy.Body.GetILProcessor().Emit(OpCodes.Call, transitive);
        destroy.Body.GetILProcessor().Emit(OpCodes.Ret);
    }

    private static void AddStateMachineScript(
        ModuleDefinition module,
        string name,
        bool async)
    {
        TypeDefinition script = AddScript(module, name);
        MethodDefinition callback = AddCallback(module, script, typeof(IUpdate), "Update");
        callback.Body.GetILProcessor().Emit(OpCodes.Ret);
        Type attributeType = async
            ? typeof(AsyncStateMachineAttribute)
            : typeof(IteratorStateMachineAttribute);
        System.Reflection.ConstructorInfo constructor =
            attributeType.GetConstructor(new[] { typeof(Type) })!;
        var attribute = new CustomAttribute(module.ImportReference(constructor));
        attribute.ConstructorArguments.Add(new CustomAttributeArgument(
            module.ImportReference(typeof(Type)),
            script));
        callback.CustomAttributes.Add(attribute);
    }

    private static void AddForeignFieldScript(ModuleDefinition module)
    {
        var state = new TypeDefinition(
            Namespace,
            "ForeignState",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        state.Fields.Add(new FieldDefinition("Value", FieldAttributes.Public, module.TypeSystem.Int32));
        module.Types.Add(state);

        TypeDefinition script = AddScript(module, "ForeignFieldScript");
        var other = new FieldDefinition("_other", FieldAttributes.Private, state);
        script.Fields.Add(other);
        MethodDefinition update = AddCallback(module, script, typeof(IUpdate), "Update");
        ILProcessor il = update.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, other);
        il.Emit(OpCodes.Ldfld, state.Fields[0]);
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ret);
    }

    private static TypeDefinition AddScript(ModuleDefinition module, string name)
    {
        var script = new TypeDefinition(
            Namespace,
            name,
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.Sealed,
            module.ImportReference(typeof(AcaciaScript)));
        System.Reflection.ConstructorInfo baseConstructor = typeof(AcaciaScript).GetConstructor(
            System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic,
            binder: null,
            Type.EmptyTypes,
            modifiers: null)!;
        var constructor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        ILProcessor il = constructor.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Call, module.ImportReference(baseConstructor));
        il.Emit(OpCodes.Ret);
        script.Methods.Add(constructor);
        module.Types.Add(script);
        return script;
    }

    private static MethodDefinition AddCallback(
        ModuleDefinition module,
        TypeDefinition script,
        Type interfaceType,
        string name)
    {
        script.Interfaces.Add(new InterfaceImplementation(module.ImportReference(interfaceType)));
        return AddMethod(script, name,
            MethodAttributes.Public | MethodAttributes.Final |
            MethodAttributes.Virtual | MethodAttributes.NewSlot);
    }

    private static void AddEmptyCallback(
        ModuleDefinition module,
        TypeDefinition script,
        Type interfaceType,
        string name)
    {
        AddCallback(module, script, interfaceType, name).Body.GetILProcessor().Emit(OpCodes.Ret);
    }

    private static MethodDefinition AddMethod(
        TypeDefinition type,
        string name,
        MethodAttributes attributes)
    {
        var method = new MethodDefinition(
            name,
            attributes | MethodAttributes.HideBySig,
            type.Module.TypeSystem.Void);
        type.Methods.Add(method);
        return method;
    }

    private static void EmitIncrement(MethodDefinition method, FieldReference field)
    {
        ILProcessor il = method.Body.GetILProcessor();
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldarg_0);
        il.Emit(OpCodes.Ldfld, field);
        il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Add);
        il.Emit(OpCodes.Stfld, field);
        il.Emit(OpCodes.Ret);
    }

    private static void EmitExternalCall(MethodDefinition callback, MethodReference called)
    {
        ILProcessor il = callback.Body.GetILProcessor();
        il.Emit(OpCodes.Call, called);
        if (called.ReturnType.MetadataType != MetadataType.Void)
            il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ret);
    }
}
