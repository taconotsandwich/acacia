using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.CompilerServices;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class NetTypeRegistryUnloadTests
{
    [Fact]
    public void CodecRegistration_DoesNotRootACollectibleMessageAssembly()
    {
        WeakReference assembly = RegisterCollectibleMessage();

        for (int attempt = 0; attempt < 10 && assembly.IsAlive; attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }

        Assert.False(assembly.IsAlive);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference RegisterCollectibleMessage()
    {
        AssemblyBuilder assembly = AssemblyBuilder.DefineDynamicAssembly(
            new AssemblyName($"AcaciaCollectibleNetMessage{Guid.NewGuid():N}"),
            AssemblyBuilderAccess.RunAndCollect
        );
        ModuleBuilder module = assembly.DefineDynamicModule("Main");
        Type messageType = module
            .DefineType(
                "CollectibleMessage",
                TypeAttributes.Public | TypeAttributes.Sealed | TypeAttributes.SequentialLayout,
                typeof(ValueType),
                [typeof(INetMessage)]
            )
            .CreateType()!;

        Type encodeType = typeof(EncodeDelegate<>).MakeGenericType(messageType);
        Type decodeType = typeof(DecodeDelegate<>).MakeGenericType(messageType);
        MethodInfo encodeMethod = typeof(NetTypeRegistryUnloadTests)
            .GetMethod(nameof(Encode), BindingFlags.NonPublic | BindingFlags.Static)!
            .MakeGenericMethod(messageType);
        MethodInfo decodeMethod = typeof(NetTypeRegistryUnloadTests)
            .GetMethod(nameof(Decode), BindingFlags.NonPublic | BindingFlags.Static)!
            .MakeGenericMethod(messageType);
        Delegate encode = Delegate.CreateDelegate(encodeType, encodeMethod);
        Delegate decode = Delegate.CreateDelegate(decodeType, decodeMethod);
        MethodInfo register = typeof(NetTypeRegistry)
            .GetMethod(nameof(NetTypeRegistry.Register))!
            .MakeGenericMethod(messageType);

        register.Invoke(null, [0xA11CEUL, ChannelKind.ReliableOrdered, encode, decode, 16]);
        return new WeakReference(assembly);
    }

    private static int Encode<T>(in T value, Span<byte> destination)
        where T : struct, INetMessage
    {
        _ = value;
        _ = destination;
        return 0;
    }

    private static bool Decode<T>(ReadOnlySpan<byte> payload, out T value)
        where T : struct, INetMessage
    {
        _ = payload;
        value = default;
        return true;
    }
}
