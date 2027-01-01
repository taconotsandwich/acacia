using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public class InputValueTests
{
    [Fact]
    public void ButtonValue_ConvertsToCommonShapes()
    {
        InputValue value = InputValue.FromButton(true);

        Assert.Equal(InputValueKind.Button, value.Kind);
        Assert.True(value.IsActuated);
        Assert.True(value.Button);
        Assert.Equal(1f, value.Axis);
        Assert.Equal(new Vector2(1f, 0f), value.Vector2);
    }

    [Fact]
    public void AxisValue_ExactReadRequiresAxisKind()
    {
        InputValue value = InputValue.FromAxis(0.5f);

        Assert.True(value.TryGetAxis(out float axis));
        Assert.Equal(0.5f, axis);
        Assert.False(value.TryGetButton(out bool button));
        Assert.True(button);
    }

    [Fact]
    public void Vector2Value_ReportsMagnitudeAsAxis()
    {
        InputValue value = InputValue.FromVector2(new Vector2(3f, 4f));

        Assert.Equal(InputValueKind.Vector2, value.Kind);
        Assert.True(value.IsActuated);
        Assert.Equal(5f, value.Axis);
        Assert.True(value.TryGetVector2(out Vector2 vector));
        Assert.Equal(new Vector2(3f, 4f), vector);
    }

    [Fact]
    public void NativeValueType_MapsToTaggedValue()
    {
        Assert.Equal(InputValueKind.Button, InputValue.FromNative(1, 1f, 0f).Kind);
        Assert.Equal(InputValueKind.Axis, InputValue.FromNative(2, 0.25f, 0f).Kind);
        Assert.Equal(InputValueKind.Vector2, InputValue.FromNative(3, 1f, 2f).Kind);
        Assert.Equal(InputValueKind.Vector3, InputValue.FromNative(4, 1f, 2f, 3f, 0f, 0f, 0f, 0f).Kind);
        Assert.Equal(InputValueKind.Quaternion, InputValue.FromNative(5, 0f, 0f, 0f, 1f, 0f, 0f, 0f).Kind);
        Assert.Equal(InputValueKind.Pose, InputValue.FromNative(6, 1f, 2f, 3f, 0f, 0f, 0f, 1f).Kind);
        Assert.Equal(InputValueKind.None, InputValue.FromNative(0, 0f, 0f).Kind);

        InputValue custom = InputValue.FromNative(
            255,
            0f,
            0f,
            0f,
            0f,
            0f,
            0f,
            0f,
            42UL,
            99UL,
            new byte[] { 1, 2 },
            true
        );
        Assert.Equal(InputValueKind.Custom, custom.Kind);
        Assert.True(custom.IsActuated);
        Assert.True(custom.TryGetCustom(42UL, 99UL, out ReadOnlyMemory<byte> payload));
        Assert.False(custom.TryGetCustom(42UL, 100UL, out _));
        Assert.Equal(new byte[] { 1, 2 }, payload.ToArray());
    }

    [Fact]
    public void NativeValueType_RejectsUnknownOrSchemaLessCustomTag()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => InputValue.FromNative(1, 2f, 0f));
        Assert.Throws<InvalidOperationException>(() => InputValue.FromNative(7, 0f, 0f));
        Assert.Throws<InvalidOperationException>(() => InputValue.FromNative(255, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            InputValue.FromNative(255, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0UL, 99UL, ReadOnlySpan<byte>.Empty)
        );
    }

    [Fact]
    public void InputValue_FiniteShapesAreRequired()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => InputValue.FromAxis(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            InputValue.FromVector2(new Vector2(float.PositiveInfinity, 0f))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => InputValue.FromVector3(new Vector3(0f, float.NaN, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            InputValue.FromQuaternion(new Quaternion(0f, 0f, 0f, float.NaN))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => InputValue.FromQuaternion(default));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            InputValue.FromPose(new InputPose(Vector3.Zero, new Quaternion(0f, 0f, float.NegativeInfinity, 1f)))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => InputValue.FromPose(new InputPose(Vector3.Zero, default)));
    }

    [Fact]
    public void BuiltInValueTypes_ReadExactTypedValues()
    {
        Assert.True(InputTypes.Button.TryRead(InputValue.FromButton(true), out bool button));
        Assert.True(button);

        Assert.True(InputTypes.Axis.TryRead(InputValue.FromAxis(0.25f), out float axis));
        Assert.Equal(0.25f, axis);

        Assert.True(InputTypes.Vector3.TryRead(InputValue.FromVector3(new Vector3(1f, 2f, 3f)), out Vector3 vector));
        Assert.Equal(new Vector3(1f, 2f, 3f), vector);
    }

    [Fact]
    public void CustomValueType_ReadsMatchingEditorTypeId()
    {
        ulong typeId = 42UL;
        ulong schemaHash = 99UL;
        InputValueType<int> intType = InputValueType<int>.Custom(
            "CustomInt",
            typeId,
            schemaHash,
            4,
            (InputValue value, out int result) =>
            {
                if (!value.TryGetCustom(typeId, schemaHash, out ReadOnlyMemory<byte> data) || data.Length != 4)
                {
                    result = 0;
                    return false;
                }

                result = BitConverter.ToInt32(data.Span);
                return true;
            }
        );

        InputValue value = InputValue.FromCustom(typeId, schemaHash, BitConverter.GetBytes(123));

        Assert.Equal(InputValueKind.Custom, value.Kind);
        Assert.Equal(typeId, value.CustomTypeId);
        Assert.Equal(schemaHash, value.CustomSchemaHash);
        Assert.Equal(schemaHash, intType.SchemaHash);
        Assert.True(intType.TryRead(value, out int result));
        Assert.Equal(123, result);
    }

    [Fact]
    public void CustomValueType_RequiresCompleteSchema()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => InputValue.FromCustom(0UL, 99UL, ReadOnlySpan<byte>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            InputValueType<int>.Custom("Broken", 42UL, 0UL, 4, (InputValue value, out int result) =>
            {
                result = 0;
                return false;
            })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            InputValueType<int>.Custom("Broken", 42UL, 99UL, -1, (InputValue value, out int result) =>
            {
                result = 0;
                return false;
            })
        );
    }

    [Fact]
    public void CustomValueType_ReadsZeroByteSchemaWithoutAcceptingNone()
    {
        ulong typeId = 42UL;
        ulong schemaHash = 99UL;
        InputValueType<bool> markerType = InputValueType<bool>.Custom(
            "Marker",
            typeId,
            schemaHash,
            0,
            (InputValue value, out bool result) =>
            {
                result = value.TryGetCustom(typeId, schemaHash, out ReadOnlyMemory<byte> data) && data.Length == 0;
                return result;
            }
        );

        Assert.False(markerType.TryRead(InputValue.None, out bool noneResult));
        Assert.False(noneResult);

        InputValue value = InputValue.FromCustom(typeId, schemaHash, ReadOnlySpan<byte>.Empty);

        Assert.False(value.IsActuated);
        Assert.True(markerType.TryRead(value, out bool result));
        Assert.True(result);

        InputValue actuatedMarker = InputValue.FromCustom(typeId, schemaHash, true, 0.25f, ReadOnlySpan<byte>.Empty);
        Assert.True(actuatedMarker.IsActuated);
        Assert.True(actuatedMarker.Button);
        Assert.Equal(0.25f, actuatedMarker.Axis);
    }

    [Fact]
    public void IntentEntry_CustomPayload_UsesPayloadOffsetAndLength()
    {
        IntentEntry entry = new()
        {
            ActionId = 7UL,
            Phase = ActionPhase.Performed,
            ValueType = 255,
            CustomTypeId = 42UL,
            CustomSchemaHash = 99UL,
            CustomActuated = 1,
            PayloadOffset = 1,
            PayloadLen = 4,
            Timestamp = 0.5,
            Frame = 9,
        };
        byte[] payloadBuffer = { 0, 1, 2, 3, 4, 5 };

        InputIntent intent = new(entry, payloadBuffer);

        Assert.Equal(new ActionId(7), intent.ActionId);
        Assert.Equal(ActionPhase.Performed, intent.Phase);
        Assert.True(intent.Value.IsActuated);
        Assert.True(intent.Value.TryGetCustom(42UL, 99UL, out ReadOnlyMemory<byte> payload));
        Assert.Equal(new byte[] { 1, 2, 3, 4 }, payload.ToArray());
    }

    [Fact]
    public void ActionContext_CustomPayload_UsesPayloadOffsetAndLength()
    {
        ActionEvent evt = new()
        {
            ActionId = 7UL,
            Phase = ActionPhase.Performed,
            ValueType = 255,
            CustomTypeId = 42UL,
            CustomSchemaHash = 99UL,
            CustomActuated = 1,
            PayloadOffset = 2,
            PayloadLen = 3,
            Timestamp = 0.5,
            Frame = 9,
        };
        byte[] payloadBuffer = { 9, 9, 5, 6, 7, 9 };

        InputActionContext context = new(evt, payloadBuffer);

        Assert.Equal(ActionPhase.Performed, context.Phase);
        Assert.True(context.Value.IsActuated);
        Assert.True(context.Value.TryGetCustom(42UL, 99UL, out ReadOnlyMemory<byte> payload));
        Assert.Equal(new byte[] { 5, 6, 7 }, payload.ToArray());
    }

    [Fact]
    public void InputIntent_RejectsInvalidPayloadRanges()
    {
        IntentEntry entry = new()
        {
            ActionId = 7UL,
            Phase = ActionPhase.Performed,
            ValueType = 0,
            PayloadOffset = 1,
            PayloadLen = 0,
            Timestamp = 0.5,
            Frame = 9,
        };

        Assert.Throws<ArgumentOutOfRangeException>(() => new InputIntent(entry, ReadOnlySpan<byte>.Empty));
    }

    [Fact]
    public void ActionContext_RejectsInvalidPayloadRangesAndSchemaLessCustom()
    {
        ActionEvent invalidRange = new()
        {
            ActionId = 7UL,
            Phase = ActionPhase.Performed,
            ValueType = 0,
            PayloadOffset = 1,
            PayloadLen = 1,
            Timestamp = 0.5,
            Frame = 9,
        };
        ActionEvent missingSchema = new()
        {
            ActionId = 7UL,
            Phase = ActionPhase.Performed,
            ValueType = 255,
            PayloadOffset = 0,
            PayloadLen = 0,
            Timestamp = 0.5,
            Frame = 9,
        };

        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new InputActionContext(invalidRange, ReadOnlySpan<byte>.Empty)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new InputActionContext(missingSchema, ReadOnlySpan<byte>.Empty)
        );
    }

    [Fact]
    public void InputAction_RejectsNullHandler()
    {
        InputAction<bool> action = new(Input.Input.PrimaryUser, 1UL, "Gameplay/Jump", InputTypes.Button);
        Assert.Throws<ArgumentNullException>(() => action.Started += null!);
        Assert.Throws<ArgumentNullException>(() => action.Performed += null!);
        Assert.Throws<ArgumentNullException>(() => action.Actuated += null!);
        Assert.Throws<ArgumentNullException>(() => action.Canceled += null!);
    }

    [Fact]
    public void InputControl_ButtonFrameQueriesRejectNonButtonControls()
    {
        using var world = NativeInputWorld.Install();
        world.DeviceFrame("""{"devices":[{"id":1,"layout":"Mouse","name":"Mouse"}]}""");
        var position = Assert.Single(Input.Input.Devices[0].Controls, control => control.Name == "Position");
        Assert.Throws<InvalidOperationException>(() => position.StartedThisFrame);
        Assert.Throws<InvalidOperationException>(() => position.CanceledThisFrame);
    }

    [Fact]
    public void InputDevice_PlatformUserIsNoneUnlessTheProviderReportsOne()
    {
        using var world = NativeInputWorld.Install();
        world.DeviceFrame(
            """{"devices":[{"id":10,"layout":"Gamepad","name":"Pad"},"""
                + """{"id":11,"layout":"Gamepad","name":"Owned","platform_user":7}]}"""
        );
        Assert.True(default(PlatformUserId).IsNone);
        Assert.Throws<ArgumentOutOfRangeException>(() => new PlatformUserId(0));
        Assert.True(Input.Input.Devices[0].PlatformUser.IsNone);
        Assert.Equal(new PlatformUserId(7), Input.Input.Devices[1].PlatformUser);
    }

    [Fact]
    public void UnsetOptionsReadAsTheDefaults()
    {
        InputProcessorOverrides overrides = default;
        Assert.Equal(Vector2.One, overrides.Scale);
        Assert.Equal(new InputProcessorOverrides(), overrides);
        Assert.Equal(new InputProcessorOverrides(Vector2.One), overrides);
        Assert.NotEqual(overrides with { Scale = new Vector2(2f, 1f) }, overrides);

        TextInputOptions options = default;
        Assert.True(options.BlockGameplayKeys);
        Assert.Null(options.CandidateArea);
        Assert.Equal(new TextInputOptions(BlockGameplayKeys: true), options);
        Assert.False((options with { BlockGameplayKeys = false }).BlockGameplayKeys);
    }
}
