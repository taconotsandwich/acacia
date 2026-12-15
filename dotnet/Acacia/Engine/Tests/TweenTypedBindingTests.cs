using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenTypedBindingTests
{
    [Fact]
    public void OffsetCompatibilityTargetsCannotBypassNativeTypeMetadata()
    {
        WithWorld(() =>
        {
            var (entity, id) = Create();
            uint offset = checked((uint)Marshal.OffsetOf<Values>(nameof(Values.V3)).ToInt64());
            var raw = new TweenBinding(id, offset);
            Assert.Throws<TweenException>(() => TweenClip.To(TweenTarget<float>.Field(entity, raw), 1, 1).Play());
            TweenBinding<Vector3>.Resolve(id, nameof(Values.V3));
            Assert.Throws<TweenException>(() => TweenClip.To(TweenTarget<float>.Field(entity, raw), 1, 1).Play());
            var handle = TweenClip.To(TweenTarget<Vector3>.Field(entity, raw), Vector3.One, 1).Play();
            handle.Complete();
            Assert.True(Ecs.TryReadData<Values>(entity, out var values));
            Assert.Equal(Vector3.One, values.V3);
            var legacy = TweenBinding.Of<Values>(v => v.Scalar);
            var scalar = TweenClip.To(TweenTarget<float>.Field(entity, legacy), 5, 1).Play();
            scalar.Complete();
            Assert.True(Ecs.TryReadData<Values>(entity, out values));
            Assert.Equal(5, values.Scalar);
            Assert.Throws<TweenException>(() => TweenTarget<Vector3>.Field(entity, legacy));
        });
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Nested
    {
        public float Amount;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Values
    {
        public float Scalar;
        public Vector2 V2;
        public Vector3 V3;
        public Vector4 V4;
        public Quaternion Rotation;
        public Color Tint;
        public Nested Inner;
    }

    [Fact]
    public void EveryTypedFieldSamplesRealNativeStorageAndSurvivesArchetypeMoves()
    {
        WithWorld(() =>
        {
            var (entity, id) = Create();
            var scalar = TweenBinding<float>.Resolve(id, nameof(Values.Scalar));
            var v2 = TweenBinding<Vector2>.Resolve(id, nameof(Values.V2));
            var v3 = TweenBinding<Vector3>.Resolve(id, nameof(Values.V3));
            var v4 = TweenBinding<Vector4>.Resolve(id, nameof(Values.V4));
            Assert.Equal(
                TweenError.TypeMismatch,
                Assert.Throws<TweenException>(() => TweenBinding<Color>.Resolve(id, nameof(Values.V4))).Error
            );
            var rotation = TweenBinding<Quaternion>.Resolve(id, nameof(Values.Rotation));
            var color = TweenBinding<Color>.Resolve(id, nameof(Values.Tint));
            var nested = TweenBinding<float>.Of<Values>(v => v.Inner.Amount);
            Assert.Equal("Inner.Amount", nested.FieldPath);
            Assert.Equal(nested, TweenBinding<float>.Resolve(id, "Inner.Amount"));
            var settings = new TweenSettings { Clock = TweenClock.Manual };
            var active = Tween.Float(entity, scalar, 10, 1, settings);
            var activeWait = active.WaitAsync(TestContext.Current.CancellationToken);
            Tween.To(TweenTargets.Component(entity, v2), new Vector2(4), 1, settings);
            Tween.To(TweenTargets.Component(entity, v3), new Vector3(6), 1, settings);
            Tween.To(TweenTargets.Component(entity, v4), Vector4.One, 1, settings);
            Tween.To(
                TweenTargets.Component(entity, rotation),
                Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 1),
                1,
                settings
            );
            Tween.Color(entity, color, Color.White, 1, settings);
            Tween.Float(entity, nested, 8, 1, settings);
            AddUnrelatedComponent(entity);
            TweenPlugin.Advance(0.5);
            Assert.True(Ecs.TryReadData<Values>(entity, out var values));
            Assert.Equal(5, values.Scalar);
            Assert.Equal(new Vector2(2), values.V2);
            Assert.Equal(new Vector3(3), values.V3);
            Assert.Equal(new Vector4(0.5f), values.V4);
            Assert.True(
                Quaternion.Dot(Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 0.5f), values.Rotation) > 0.99999f
            );
            Assert.Equal(0.735357f, values.Tint.R, 5);
            Assert.Equal(0.735357f, values.Tint.G, 5);
            Assert.Equal(0.735357f, values.Tint.B, 5);
            Assert.Equal(0.5f, values.Tint.A);
            Assert.Equal(4, values.Inner.Amount);
            active.Pause();
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_entity_remove_component(entity.Inner, new ComponentTypeId { Id = (UIntPtr)id })
            );
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.BindingInvalidated, activeWait.Outcome());
            Assert.Equal(0u, Tween.ActiveCount);
        });
    }

    [Fact]
    public void FieldMetadataRejectsWrongTypesOffsetsAndSelectors()
    {
        WithWorld(() =>
        {
            var (entity, id) = Create();
            var field = TweenBinding<Vector3>.Resolve(id, nameof(Values.V3));
            Assert.Throws<TweenException>(() => TweenBinding<Quaternion>.Resolve(id, nameof(Values.V3)));
            Assert.Throws<TweenException>(() => TweenBinding<float>.Register(id, nameof(Values.V3), field.ByteOffset));
            Assert.Throws<TweenException>(() => TweenBinding<Vector3>.Register(id, "overflow", uint.MaxValue));
            Assert.Throws<TweenException>(() => TweenBinding<Vector3>.Register(id, "unaligned", 1));
            Assert.Throws<TweenException>(() => TweenBinding<float>.Resolve(id, "absent"));
            Assert.Throws<TweenException>(() => TweenBinding<float>.Of<Values>(v => v.Scalar + 1));
            var captured = new Values();
            Assert.Throws<TweenException>(() => TweenBinding<float>.Of<Values>(v => captured.Scalar));
            Assert.Throws<TweenException>(() => TweenTargets.Component(entity, default(TweenBinding<float>)));
            Assert.Throws<TweenException>(() => TweenBinding<float>.Resolve(id, "Inner..Amount"));
            Assert.Equal(0u, Tween.ActiveCount);
        });
    }

    private static unsafe (EntityRef, uint) Create()
    {
        uint id = NativeTestFixtures.acacia_test_world_register_component((uint)sizeof(Values), 4);
        Assert.NotEqual(0u, id);
        Ecs.RegisterComponentTypeId<Values>((UIntPtr)id);
        var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
        Values values = new() { Rotation = Quaternion.Identity };
        Assert.Equal(
            StatusCode.Ok,
            NativeMethods.acacia_entity_add_component(
                entity.Inner,
                new ComponentTypeId { Id = (UIntPtr)id },
                (IntPtr)(&values),
                (UIntPtr)sizeof(Values)
            )
        );
        return (entity, id);
    }

    private static unsafe void AddUnrelatedComponent(EntityRef entity)
    {
        uint id = NativeTestFixtures.acacia_test_world_register_component(4, 4);
        uint value = 123;
        Assert.Equal(
            StatusCode.Ok,
            NativeMethods.acacia_entity_add_component(
                entity.Inner,
                new ComponentTypeId { Id = (UIntPtr)id },
                (IntPtr)(&value),
                (UIntPtr)4
            )
        );
    }

    private static void WithWorld(Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "typed tween bindings",
                "acacia_tween_binding_resolve",
                "acacia_test_world_register_component"
            )
        )
            return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            TweenPlugin.Initialize(16);
            action();
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
