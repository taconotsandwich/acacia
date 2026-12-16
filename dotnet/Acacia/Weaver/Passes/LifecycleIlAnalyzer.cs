using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

internal sealed class LifecycleIlAnalyzer
{
    private static readonly HashSet<string> StateMachineAttributes = new(StringComparer.Ordinal)
    {
        "System.Runtime.CompilerServices.AsyncStateMachineAttribute",
        "System.Runtime.CompilerServices.IteratorStateMachineAttribute",
        "System.Runtime.CompilerServices.AsyncIteratorStateMachineAttribute",
    };

    private readonly ModuleDefinition _module;
    private readonly TypeDefinition _script;
    private readonly HashSet<MethodDefinition> _visited = new();

    private LifecycleIlAnalyzer(ModuleDefinition module, TypeDefinition script)
    {
        _module = module;
        _script = script;
    }

    internal static LifecycleAccessMode Classify(
        ModuleDefinition module,
        TypeDefinition script,
        MethodDefinition callback
    )
    {
        var analyzer = new LifecycleIlAnalyzer(module, script);
        return analyzer.IsSafe(callback) ? LifecycleAccessMode.Declared : LifecycleAccessMode.WorldExclusive;
    }

    private bool IsSafe(MethodDefinition method)
    {
        if (!_visited.Add(method))
            return true;
        if (!HasManagedBody(method) || HasStateMachineAttribute(method))
            return false;
        if (HasPointerShape(method))
            return false;

        foreach (Instruction instruction in method.Body.Instructions)
        {
            if (IsUnsafeOpcode(instruction.OpCode.Code))
                return false;
            if (instruction.Operand is FieldReference field && !IsSafeField(method, instruction, field))
                return false;
            if (instruction.Operand is MethodReference called && !IsSafeCall(instruction, called))
                return false;
        }
        return true;
    }

    private bool IsSafeCall(Instruction instruction, MethodReference reference)
    {
        if (instruction.OpCode.Code == Code.Calli)
            return false;
        if (IsEngineType(reference.DeclaringType) || HasPointerShape(reference))
            return false;

        MethodDefinition? method = TryResolve(reference);
        if (method is null)
            return false;
        if (!SameModule(method.Module, _module))
            return IsAllowedFrameworkCall(instruction, reference, method);
        if (!HasManagedBody(method) || HasStateMachineAttribute(method))
            return false;

        if (instruction.OpCode.Code == Code.Callvirt)
        {
            if (method.DeclaringType.IsInterface)
                return false;
            bool staticallyBound = method.IsFinal || !method.IsVirtual || method.DeclaringType.IsSealed;
            if (!staticallyBound)
                return false;
        }

        if (
            !method.IsStatic
            && !method.IsConstructor
            && !LifecycleCallbackResolver.IsScriptOwnedType(method.DeclaringType, _script)
        )
        {
            return false;
        }

        return IsSafe(method);
    }

    private bool IsSafeField(MethodDefinition method, Instruction instruction, FieldReference reference)
    {
        FieldDefinition? field = TryResolve(reference);
        if (field is null || HasPointerShape(field.FieldType))
            return false;

        Code code = instruction.OpCode.Code;
        if (code is Code.Ldsflda or Code.Ldflda)
            return false;
        if (field.IsStatic)
        {
            if (code == Code.Stsfld)
                return false;
            return field.IsLiteral || (field.IsInitOnly && IsImmutableScalar(field.FieldType));
        }

        if (LifecycleCallbackResolver.IsScriptOwnedType(field.DeclaringType, _script))
            return true;
        return method.IsConstructor && SameType(field.DeclaringType, method.DeclaringType);
    }

    private static bool HasManagedBody(MethodDefinition method)
    {
        if (!method.HasBody || method.IsAbstract || method.IsPInvokeImpl)
            return false;
        MethodImplAttributes codeType = method.ImplAttributes & MethodImplAttributes.CodeTypeMask;
        MethodImplAttributes managed = method.ImplAttributes & MethodImplAttributes.ManagedMask;
        return codeType == MethodImplAttributes.IL && managed != MethodImplAttributes.Unmanaged;
    }

    private static bool HasStateMachineAttribute(MethodDefinition method) =>
        method.CustomAttributes.Any(attribute => StateMachineAttributes.Contains(attribute.AttributeType.FullName));

    private static bool HasPointerShape(MethodReference method) =>
        HasPointerShape(method.ReturnType)
        || method.Parameters.Any(parameter => HasPointerShape(parameter.ParameterType));

    private static bool HasPointerShape(MethodDefinition method) =>
        HasPointerShape((MethodReference)method)
        || method.Body.Variables.Any(variable => variable.IsPinned || HasPointerShape(variable.VariableType));

    private static bool HasPointerShape(TypeReference type)
    {
        while (type is TypeSpecification specification)
        {
            if (type is PointerType or FunctionPointerType or ByReferenceType)
                return true;
            type = specification.ElementType;
        }
        return false;
    }

    private static bool IsUnsafeOpcode(Code code) =>
        code
            is Code.Calli
                or Code.Jmp
                or Code.Arglist
                or Code.Localloc
                or Code.Cpblk
                or Code.Initblk
                or Code.Mkrefany
                or Code.Refanytype
                or Code.Refanyval
                or Code.Ldftn
                or Code.Ldvirtftn
                or Code.Ldelem_I
                or Code.Ldelem_I1
                or Code.Ldelem_I2
                or Code.Ldelem_I4
                or Code.Ldelem_I8
                or Code.Ldelem_U1
                or Code.Ldelem_U2
                or Code.Ldelem_U4
                or Code.Ldelem_R4
                or Code.Ldelem_R8
                or Code.Ldelem_Ref
                or Code.Ldelem_Any
                or Code.Ldelema
                or Code.Stelem_I
                or Code.Stelem_I1
                or Code.Stelem_I2
                or Code.Stelem_I4
                or Code.Stelem_I8
                or Code.Stelem_R4
                or Code.Stelem_R8
                or Code.Stelem_Ref
                or Code.Stelem_Any
                or Code.Ldflda
                or Code.Ldsflda
                or Code.Unaligned
                or Code.Volatile
                or Code.Ldind_I
                or Code.Ldind_I1
                or Code.Ldind_I2
                or Code.Ldind_I4
                or Code.Ldind_I8
                or Code.Ldind_R4
                or Code.Ldind_R8
                or Code.Ldind_Ref
                or Code.Ldind_U1
                or Code.Ldind_U2
                or Code.Ldind_U4
                or Code.Stind_I
                or Code.Stind_I1
                or Code.Stind_I2
                or Code.Stind_I4
                or Code.Stind_I8
                or Code.Stind_R4
                or Code.Stind_R8
                or Code.Stind_Ref;

    private static bool IsAllowedFrameworkCall(
        Instruction instruction,
        MethodReference reference,
        MethodDefinition method
    )
    {
        string type = reference.DeclaringType.FullName;
        if (type == "System.Object")
        {
            return reference.Name == ".ctor" || (reference.Name == "ReferenceEquals" && method.IsStatic);
        }
        if (type is "System.Math" or "System.MathF")
            return method.IsStatic;
        if (type == "System.String")
        {
            if (reference.Name == "Concat")
            {
                return reference.Parameters.All(parameter =>
                    parameter.ParameterType.MetadataType == MetadataType.String
                );
            }
            return reference.Name
                is "Equals"
                    or "CompareOrdinal"
                    or "op_Equality"
                    or "op_Inequality"
                    or "get_Length"
                    or "get_Chars";
        }
        if (type.StartsWith("System.Nullable`1", StringComparison.Ordinal))
            return instruction.OpCode.Code != Code.Callvirt || method.IsFinal;
        return false;
    }

    private static bool IsImmutableScalar(TypeReference type)
    {
        if (type.Resolve()?.IsEnum == true)
            return true;
        return type.MetadataType
            is MetadataType.Boolean
                or MetadataType.Byte
                or MetadataType.SByte
                or MetadataType.Char
                or MetadataType.Int16
                or MetadataType.UInt16
                or MetadataType.Int32
                or MetadataType.UInt32
                or MetadataType.Int64
                or MetadataType.UInt64
                or MetadataType.Single
                or MetadataType.Double
                or MetadataType.IntPtr
                or MetadataType.UIntPtr
                or MetadataType.String;
    }

    private static bool IsEngineType(TypeReference type) =>
        type.Scope switch
        {
            AssemblyNameReference assembly => assembly.Name == "Acacia.Engine",
            ModuleDefinition module => module.Assembly.Name.Name == "Acacia.Engine",
            _ => false,
        };

    private static bool SameModule(ModuleDefinition left, ModuleDefinition right) =>
        ReferenceEquals(left, right) || left.Assembly.Name.FullName == right.Assembly.Name.FullName;

    private static bool SameType(TypeReference left, TypeReference right) =>
        left.FullName == right.FullName && left.Scope.Name == right.Scope.Name;

    private static MethodDefinition? TryResolve(MethodReference method)
    {
        try
        {
            return method.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }

    private static FieldDefinition? TryResolve(FieldReference field)
    {
        try
        {
            return field.Resolve();
        }
        catch (AssemblyResolutionException)
        {
            return null;
        }
    }
}
