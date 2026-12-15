using Mono.Cecil;
using Mono.Cecil.Cil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    /// <summary>
    /// Point every expression tree that names a woven field at the property
    /// that replaces it. The compiler builds <c>s =&gt; s.Count</c> as
    /// <c>Expression.Field(s, FieldInfo.GetFieldFromHandle(ldtoken Count))</c>,
    /// a token that dangles once the field is removed, so those three
    /// instructions become what it emits for a property:
    /// <c>Expression.Property(s, (MethodInfo)MethodBase.GetMethodFromHandle(ldtoken get_Count))</c>.
    /// <paramref name="getters"/> maps each field about to be removed to its
    /// property getter, or to null for an array or collection field, which has
    /// no single value to name; such a token, or one used any other way, is a
    /// loud error naming the method.
    /// </summary>
    private static void RewriteFieldTokens(
        IEnumerable<MethodDefinition> methods,
        IReadOnlyDictionary<FieldDefinition, MethodDefinition?> getters
    )
    {
        foreach (MethodDefinition method in methods)
        {
            foreach (Instruction token in method.Body.Instructions.ToArray())
            {
                if (token.OpCode != OpCodes.Ldtoken || token.Operand is not FieldReference field)
                {
                    continue;
                }

                FieldDefinition? definition = field.Resolve();
                if (definition is null || !getters.TryGetValue(definition, out MethodDefinition? getter))
                {
                    continue;
                }

                RewriteFieldToken(method, token, field, getter);
            }
        }
    }

    private static void RewriteFieldToken(
        MethodDefinition method,
        Instruction token,
        FieldReference field,
        MethodDefinition? getter
    )
    {
        Instruction? lookup = token.Next;
        Instruction? factory = lookup?.Next;
        if (getter is null)
        {
            throw new WeaverException(
                $"'{method.FullName}' names the woven field '{field.FullName}' by its token, as an "
                    + "expression tree does, but an array or collection field has no property to name it by. "
                    + "Read it in ordinary code instead."
            );
        }

        if (
            !IsStaticCall(lookup, "System.Reflection.FieldInfo", "GetFieldFromHandle", 1)
            || !IsStaticCall(factory, "System.Linq.Expressions.Expression", "Field", 2)
            || ((MethodReference)factory!.Operand).Parameters[1].ParameterType.FullName != "System.Reflection.FieldInfo"
        )
        {
            throw new WeaverException(
                $"'{method.FullName}' takes the token of the woven field '{field.FullName}' outside a "
                    + "member access in an expression tree (s => s.Field), the only use the weave can "
                    + "point at the field's property."
            );
        }

        ModuleDefinition module = method.Module;
        var fieldLookup = (MethodReference)lookup!.Operand;
        var fieldFactory = (MethodReference)factory.Operand;
        IMetadataScope reflection = fieldLookup.DeclaringType.Scope;
        var methodBase = new TypeReference("System.Reflection", "MethodBase", module, reflection);
        var methodInfo = new TypeReference("System.Reflection", "MethodInfo", module, reflection);
        var methodHandle = new TypeReference("System", "RuntimeMethodHandle", module, reflection, valueType: true);

        var methodLookup = new MethodReference("GetMethodFromHandle", methodBase, methodBase);
        methodLookup.Parameters.Add(new ParameterDefinition(methodHandle));
        var propertyFactory = new MethodReference("Property", fieldFactory.ReturnType, fieldFactory.DeclaringType);
        propertyFactory.Parameters.Add(new ParameterDefinition(fieldFactory.Parameters[0].ParameterType));
        propertyFactory.Parameters.Add(new ParameterDefinition(methodInfo));

        token.Operand = getter;
        lookup.Operand = methodLookup;
        method.Body.GetILProcessor().InsertAfter(lookup, Instruction.Create(OpCodes.Castclass, methodInfo));
        factory.Operand = propertyFactory;
    }

    private static bool IsStaticCall(Instruction? instruction, string declaringType, string name, int parameters) =>
        instruction?.OpCode == OpCodes.Call
        && instruction.Operand is MethodReference method
        && !method.HasThis
        && method.Name == name
        && method.DeclaringType.FullName == declaringType
        && method.Parameters.Count == parameters;
}
