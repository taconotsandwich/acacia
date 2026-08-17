using Acacia.Engine.Cameras3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class NativeComponentCacheTests
{
    [Fact]
    public void GetOrCreate_ReturnsSameWrapper_ForSameEntityAndKind()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };
        int created = 0;

        var first = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () =>
            {
                created++;
                return new Rigidbody3D(new EntityRef(entity));
            });
        var second = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () =>
            {
                created++;
                return new Rigidbody3D(new EntityRef(entity));
            });

        Assert.Same(first, second);
        Assert.Equal(1, created);
    }

    [Fact]
    public void GetOrCreate_SeparatesEntityGenerations()
    {
        NativeComponentCache.ClearForTests();
        var firstGeneration = new Entity { Bits = 0x0000000100000001UL };
        var secondGeneration = new Entity { Bits = 0x0000000200000001UL };

        var first = NativeComponentCache.GetOrCreate(
            firstGeneration,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(firstGeneration)));
        var second = NativeComponentCache.GetOrCreate(
            secondGeneration,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(secondGeneration)));

        Assert.NotSame(first, second);
    }

    [Fact]
    public void GetOrCreate_SeparatesComponentKinds()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var rigidbody = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(entity)));
        var camera = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Camera3D,
            () => new Camera3D(new EntityRef(entity)));

        Assert.NotSame(rigidbody, camera);
    }

    [Fact]
    public void Transform3DFor_ReturnsSameWrapper_ForSameEntity()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var first = Transform3D.For(entity);
        var second = Transform3D.For(entity);

        Assert.Same(first, second);
        Assert.Same(first, first.Transform3D);
    }

    [Fact]
    public void Transform2DFor_ReturnsSameWrapper_ForSameEntity()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var first = Transform2D.For(entity);
        var second = Transform2D.For(entity);

        Assert.Same(first, second);
        Assert.Same(first, first.Transform2D);
    }

    [Fact]
    public void Transform3DAndTransform2D_AreSeparateCachedWrappers()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var transform3D = Transform3D.For(entity);
        var transform2D = Transform2D.For(entity);

        Assert.NotSame(transform3D, transform2D);
    }

    [Fact]
    public void AudioSource3DAndAudioSource2D_AreSeparateCachedWrappers()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var source3D = Assert.IsType<AudioSource3D>(NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.AudioSource3D,
            () => new AudioSource3D(new EntityRef(entity))));
        var source2D = Assert.IsType<AudioSource2D>(NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.AudioSource2D,
            () => new AudioSource2D(new EntityRef(entity))));

        Assert.NotSame(source3D, source2D);
        Assert.Same(Transform3D.For(entity), source3D.Transform3D);
        Assert.Same(Transform2D.For(entity), source2D.Transform2D);
    }

    [Fact]
    public void NativeComponentConstructors_ShareCachedTransform()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var transform = Transform3D.For(entity);
        var rigidbody = new Rigidbody3D(new EntityRef(entity));

        Assert.Same(transform, rigidbody.Transform3D);
    }

    [Fact]
    public void Native2DComponentConstructors_ShareCachedTransform2D()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var transform = Transform2D.For(entity);
        var rigidbody = new Rigidbody2D(new EntityRef(entity));

        Assert.Same(transform, rigidbody.Transform2D);
    }

    [Fact]
    public void Remove_DropsCachedWrapper()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var first = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(entity)));
        NativeComponentCache.Remove(entity, ManagedComponentKind.Rigidbody3D);
        var second = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(entity)));

        Assert.NotSame(first, second);
    }

    [Fact]
    public void RemoveEntity_DropsAllWrappersForEntity()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };

        var rigidbody = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(entity)));
        var camera = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Camera3D,
            () => new Camera3D(new EntityRef(entity)));

        NativeComponentCache.RemoveEntity(entity);

        var nextRigidbody = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(entity)));
        var nextCamera = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Camera3D,
            () => new Camera3D(new EntityRef(entity)));

        Assert.NotSame(rigidbody, nextRigidbody);
        Assert.NotSame(camera, nextCamera);
    }

    [Fact]
    public void EntityDestroyed_DropsOnlyTheDestroyedEntityBucket()
    {
        NativeComponentCache.ClearForTests();
        var destroyed = new Entity { Bits = 0x0000000100000001UL };
        var survivor = new Entity { Bits = 0x0000000100000002UL };

        var destroyedRigidbody = NativeComponentCache.GetOrCreate(
            destroyed,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(destroyed)));
        NativeComponentCache.GetOrCreate(
            destroyed,
            ManagedComponentKind.Camera3D,
            () => new Camera3D(new EntityRef(destroyed)));
        var survivorRigidbody = NativeComponentCache.GetOrCreate(
            survivor,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(survivor)));

        Assert.Equal((2, 5), NativeComponentCache.CountsForTests());
        ScriptBridge.InvokeEntityDestroyed(destroyed.Bits);
        Assert.Equal((1, 2), NativeComponentCache.CountsForTests());

        var nextDestroyedRigidbody = NativeComponentCache.GetOrCreate(
            destroyed,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(destroyed)));
        var nextSurvivorRigidbody = NativeComponentCache.GetOrCreate(
            survivor,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(survivor)));
        Assert.NotSame(destroyedRigidbody, nextDestroyedRigidbody);
        Assert.Same(survivorRigidbody, nextSurvivorRigidbody);
    }
}
