using Acacia.Engine.Tweening;
using System.Reflection;
using System.Reflection.Emit;
using Xunit;

namespace Acacia.Engine.Tests;

public class EcsPlayExitTests
{
    [Fact]
    public void PlayExitResetRemovesOnlyCollectibleComponentTypeKeys()
    {
        Ecs.RegisterComponentTypeId<NonCollectibleData>((UIntPtr)7_001);

        AssemblyBuilder assembly = AssemblyBuilder.DefineDynamicAssembly(
            new AssemblyName($"Acacia.EcsPlayExitTests.{Guid.NewGuid():N}"),
            AssemblyBuilderAccess.RunAndCollect);
        ModuleBuilder module = assembly.DefineDynamicModule("Main");
        TypeBuilder builder = module.DefineType(
            $"CollectibleData_{Guid.NewGuid():N}",
            TypeAttributes.Public
                | TypeAttributes.Sealed
                | TypeAttributes.SequentialLayout,
            typeof(ValueType));
        builder.DefineField("Value", typeof(int), FieldAttributes.Public);
        Type collectibleType = builder.CreateTypeInfo()!.AsType();

        MethodInfo registration = typeof(Ecs).GetMethod(
            "RegisterComponentTypeId",
            BindingFlags.Static | BindingFlags.NonPublic)!;
        registration.MakeGenericMethod(collectibleType).Invoke(null, new object[] { (UIntPtr)7_002 });
        FieldInfo collectibleField = collectibleType.GetField("Value")!;
        TweenBinding cachedBinding = TweenBindingCache.GetOrAdd(collectibleType, collectibleField);

        Assert.True(collectibleType.Assembly.IsCollectible);
        Assert.Equal(7_001U, Ecs.GetComponentTypeIdRaw(typeof(NonCollectibleData)));
        Assert.Equal(7_002U, Ecs.GetComponentTypeIdRaw(collectibleType));
        Assert.Equal(7_002U, cachedBinding.ComponentType);

        Ecs.ResetForPlayExit();
        TweenBindingCache.ResetForPlayExit();

        Assert.Equal(7_001U, Ecs.GetComponentTypeIdRaw(typeof(NonCollectibleData)));
        Assert.Equal(0U, Ecs.GetComponentTypeIdRaw(collectibleType));
        TweenException error = Assert.Throws<TweenException>(
            () => TweenBindingCache.GetOrAdd(collectibleType, collectibleField));
        Assert.Equal(TweenError.MissingBinding, error.Error);
    }

    private struct NonCollectibleData
    {
    }
}
