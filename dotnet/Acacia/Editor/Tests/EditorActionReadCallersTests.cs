using System.Reflection;
using System.Reflection.Emit;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// A batch that carries an error has no events and a next cursor at the live end, so a
/// reader that takes that cursor without looking at <see cref="UIActionBatch.Error"/>
/// skips every action the stream still held. <see cref="EditorActionReads.Unread"/> is
/// the one read in the editor that looks, so every method of the editor assembly that
/// names <see cref="UIPresentation.ReadActions"/> must hand it to that read instead of
/// calling it. This walks the IL of every method the assembly compiles, its lambdas and
/// iterators included, since a source check would miss a read reached through an alias.
/// </summary>
public sealed class EditorActionReadCallersTests
{
    private static readonly Dictionary<short, OpCode> OpCodesByValue = typeof(OpCodes)
        .GetFields(BindingFlags.Public | BindingFlags.Static)
        .Select(field => (OpCode)field.GetValue(null)!)
        .ToDictionary(code => code.Value);

    [Fact]
    public void EveryReadOfACanvasActionStreamGoesThroughTheSharedRead()
    {
        var offenders = new List<string>();
        int handedOver = 0;
        foreach (MethodBase method in CompiledMethods(typeof(EditorActionReads).Assembly))
        {
            var references = MethodReferences(method).ToList();
            var reads = references.Where(reference => IsReadActions(reference.Target)).ToList();
            if (reads.Count == 0)
                continue;
            string name = $"{method.DeclaringType?.FullName}.{method.Name}";
            if (reads.Any(read => read.Code != OpCodes.Ldftn && read.Code != OpCodes.Ldvirtftn))
            {
                offenders.Add($"{name} calls UIPresentation.ReadActions itself.");
                continue;
            }
            if (!references.Any(reference => IsUnread(reference.Target)))
            {
                offenders.Add(
                    $"{name} takes UIPresentation.ReadActions as a delegate but never hands it to EditorActionReads."
                        + "Unread."
                );
                continue;
            }
            handedOver++;
        }

        // Guards against a vacuous pass: the walk must reach the hosts that read.
        Assert.True(handedOver > 0, "no method of the editor assembly reads a canvas's actions");
        Assert.True(
            offenders.Count == 0,
            "Read a canvas's actions through EditorActionReads.Unread, which checks the batch's error:"
                + Environment.NewLine
                + string.Join(Environment.NewLine, offenders)
        );
    }

    private static bool IsReadActions(MethodBase? method) =>
        method?.DeclaringType == typeof(UIPresentation) && method.Name == nameof(UIPresentation.ReadActions);

    private static bool IsUnread(MethodBase? method) =>
        method?.DeclaringType == typeof(EditorActionReads) && method.Name == nameof(EditorActionReads.Unread);

    private static IEnumerable<MethodBase> CompiledMethods(Assembly assembly)
    {
        const BindingFlags declared =
            BindingFlags.DeclaredOnly
            | BindingFlags.Instance
            | BindingFlags.Static
            | BindingFlags.Public
            | BindingFlags.NonPublic;
        foreach (Type type in assembly.GetTypes())
        {
            foreach (MethodInfo method in type.GetMethods(declared))
                yield return method;
            foreach (ConstructorInfo constructor in type.GetConstructors(declared))
                yield return constructor;
        }
    }

    /// <summary>Every instruction of <paramref name="method"/> whose operand is a method, with that method.</summary>
    private static IEnumerable<(OpCode Code, MethodBase? Target)> MethodReferences(MethodBase method)
    {
        byte[]? il = method.GetMethodBody()?.GetILAsByteArray();
        if (il is null)
            yield break;
        Type[]? typeArguments = method.DeclaringType is { IsGenericType: true } declaring
            ? declaring.GetGenericArguments()
            : null;
        Type[]? methodArguments = method.IsGenericMethod ? method.GetGenericArguments() : null;
        int offset = 0;
        while (offset < il.Length)
        {
            short value = il[offset++];
            if (value == 0xFE)
                value = unchecked((short)(0xFE00 | il[offset++]));
            OpCode code = OpCodesByValue[value];
            if (code.OperandType == OperandType.InlineMethod)
            {
                int token = BitConverter.ToInt32(il, offset);
                yield return (code, method.Module.ResolveMethod(token, typeArguments, methodArguments));
            }
            offset += OperandSize(code.OperandType, il, offset);
        }
    }

    private static int OperandSize(OperandType operand, byte[] il, int offset) =>
        operand switch
        {
            OperandType.InlineNone => 0,
            OperandType.ShortInlineBrTarget or OperandType.ShortInlineI or OperandType.ShortInlineVar => 1,
            OperandType.InlineVar => 2,
            OperandType.InlineI8 or OperandType.InlineR => 8,
            OperandType.InlineSwitch => 4 + 4 * BitConverter.ToInt32(il, offset),
            _ => 4,
        };
}
