using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Numerics;
using System.Text;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Validates managed encoding and decoding of the 168-byte <c>FfiUIEvent</c> format and
/// <c>acacia_ui_api::value_codec</c> payloads.
/// </summary>
public class UIEventWireDecoderTests
{
    [Fact]
    public void PointerEventRoundTripsFactsAndCoordinates()
    {
        var init = BaseInit("pointermove", bubbles: true, cancelable: false, composed: true);
        var facts = new UIPointerFacts(
            Pointer: 1,
            PointerType: UIPointerType.Mouse,
            Button: UIPointerButton.Primary,
            Buttons: UIPointerButtons.Primary | UIPointerButtons.Secondary,
            Window: new Vector2(12.5f, 20.25f),
            Delta: new Vector2(2.5f, -1.0f),
            Pressure: 0.75f,
            ClickCount: 2
        );
        byte[] bytes = UIEventCodec.Write(new PointerEvent(in init, in facts));

        UIEvent decoded = UIEventCodec.Read(bytes, frameOverride: 4, sequenceOverride: 9);

        var pointer = Assert.IsType<PointerEvent>(decoded);
        Assert.Equal("pointermove", pointer.EventType);
        Assert.Equal(MakeElement(3, 1), pointer.CurrentTarget);
        Assert.Equal(MakeElement(3, 1), pointer.Target);
        Assert.Equal(4ul, pointer.Frame);
        Assert.Equal(9ul, pointer.Sequence);
        Assert.True(pointer.Bubbles);
        Assert.True(pointer.Composed);
        Assert.False(pointer.Cancelable);
        Assert.Equal(1ul, pointer.PointerId);
        Assert.Equal(UIPointerType.Mouse, pointer.PointerType);
        Assert.Equal(UIPointerButton.Primary, pointer.Button);
        Assert.Equal(UIPointerButtons.Primary | UIPointerButtons.Secondary, pointer.Buttons);
        Assert.Equal(12.5f, pointer.ClientX);
        Assert.Equal(20.25f, pointer.ClientY);
        Assert.Equal(2.5f, pointer.MovementX);
        Assert.Equal(-1.0f, pointer.MovementY);
        Assert.Equal(0.75f, pointer.Pressure);
        Assert.Equal(2u, pointer.ClickCount);
    }

    [Fact]
    public void InputAndChangeEventsRoundTripTypedValues()
    {
        var changeInit = BaseInit("change", bubbles: true, cancelable: false, composed: false);
        byte[] changeBytes = UIEventCodec.Write(
            new InputEvent(in changeInit, UIPropertyId.Value, new UIValue.Text("hello"))
        );
        var input = Assert.IsType<InputEvent>(UIEventCodec.Read(changeBytes, 4, 10));
        Assert.Equal("change", input.EventType);
        Assert.Equal(UIPropertyId.Value, input.Property);
        Assert.Equal("hello", Assert.IsType<UIValue.Text>(input.Value).Value);

        var numInit = BaseInit("input", bubbles: true, cancelable: false, composed: false);
        byte[] numBytes = UIEventCodec.Write(new InputEvent(in numInit, UIPropertyId.Value, new UIValue.Number(0.75)));
        var numInput = Assert.IsType<InputEvent>(UIEventCodec.Read(numBytes, 2, 5));
        Assert.Equal("input", numInput.EventType);
        Assert.Equal(0.75, Assert.IsType<UIValue.Number>(numInput.Value).Value);
    }

    [Fact]
    public void KeyboardEventRoundTripsKeyAndModifiers()
    {
        var init = BaseInit(
            "keydown",
            bubbles: true,
            cancelable: true,
            composed: true,
            modifiers: UIActionModifiers.Shift | UIActionModifiers.Control
        );
        byte[] bytes = UIEventCodec.Write(new KeyboardEvent(in init, "Enter", true, true, false, false, false));

        var keyboard = Assert.IsType<KeyboardEvent>(UIEventCodec.Read(bytes, 1, 2));
        Assert.Equal("keydown", keyboard.EventType);
        Assert.Equal("Enter", keyboard.Key);
        Assert.True(keyboard.ShiftKey);
        Assert.True(keyboard.CtrlKey);
        Assert.False(keyboard.AltKey);
        Assert.False(keyboard.MetaKey);
        Assert.False(keyboard.Repeat);
        Assert.True(keyboard.Cancelable);
    }

    [Fact]
    public void KeyboardEventRoundTripsRepeatWithoutModifiers()
    {
        var init = BaseInit("keydown", bubbles: true, cancelable: true, composed: true);
        byte[] bytes = UIEventCodec.Write(new KeyboardEvent(in init, "KeyG", false, false, false, false, true));

        var keyboard = Assert.IsType<KeyboardEvent>(UIEventCodec.Read(bytes, 1, 2));
        Assert.True(keyboard.Repeat);
        Assert.False(keyboard.ShiftKey);
        Assert.False(keyboard.CtrlKey);
        Assert.False(keyboard.AltKey);
        Assert.False(keyboard.MetaKey);
    }

    [Fact]
    public void FocusToggleCommandDragWheelAndScrollRoundTrip()
    {
        var focusInit = BaseInit("focus", false, false, true);
        var focus = Assert.IsType<FocusEvent>(
            UIEventCodec.Read(UIEventCodec.Write(new FocusEvent(in focusInit, MakeElement(9, 2))))
        );
        Assert.Equal("focus", focus.EventType);
        Assert.Equal(MakeElement(9, 2), focus.RelatedTarget);

        var toggleInit = BaseInit("toggle", false, false, false);
        var toggle = Assert.IsType<ToggleEvent>(
            UIEventCodec.Read(
                UIEventCodec.Write(new ToggleEvent(in toggleInit, MakeElement(14, 3), true, UIPopupReason.Invoke))
            )
        );
        Assert.Equal("toggle", toggle.EventType);
        Assert.Equal(MakeElement(14, 3), toggle.Popup);
        Assert.True(toggle.IsOpen);
        Assert.Equal(UIPopupReason.Invoke, toggle.Reason);

        var cmdInit = BaseInit("command", true, true, false);
        var command = Assert.IsType<CommandEvent>(
            UIEventCodec.Read(UIEventCodec.Write(new CommandEvent(in cmdInit, new UIActionId(42), null)))
        );
        Assert.Equal("command", command.EventType);
        Assert.Equal(new UIActionId(42), command.Command);
        Assert.Null(command.Argument);

        var dragInit = BaseInit("dragstart", true, true, true);
        var drag = Assert.IsType<DragEvent>(
            UIEventCodec.Read(
                UIEventCodec.Write(
                    new DragEvent(in dragInit, MakeElement(5, 1), null, 33.0f, 44.0f, new UIValue.Integer(77))
                )
            )
        );
        Assert.Equal("dragstart", drag.EventType);
        Assert.Equal(MakeElement(5, 1), drag.Source);
        Assert.Null(drag.DropTarget);
        Assert.Equal(33.0f, drag.ClientX);
        Assert.Equal(44.0f, drag.ClientY);
        Assert.Equal(77L, Assert.IsType<UIValue.Integer>(drag.Value).Value);

        var wheelInit = BaseInit("wheel", true, true, true, phase: UIDispatchPhase.Bubble);
        var wheel = Assert.IsType<WheelEvent>(
            UIEventCodec.Read(
                UIEventCodec.Write(new WheelEvent(in wheelInit, -2.0f, 3.0f, UIWheelDeltaMode.Line, 10.0f, 15.0f))
            )
        );
        Assert.Equal("wheel", wheel.EventType);
        Assert.Equal(UIDispatchPhase.Bubble, wheel.DispatchPhase);
        Assert.Equal(-2.0f, wheel.DeltaX);
        Assert.Equal(3.0f, wheel.DeltaY);
        Assert.Equal(UIWheelDeltaMode.Line, wheel.DeltaMode);
        Assert.Equal(10.0f, wheel.ClientX);
        Assert.Equal(15.0f, wheel.ClientY);

        var scrollInit = BaseInit("scroll", false, false, false, scrollDelta: new Vector2(4.0f, -8.5f));
        UIEvent scroll = UIEventCodec.Read(UIEventCodec.Write(new UIEvent(in scrollInit)));
        Assert.Equal("scroll", scroll.EventType);
        Assert.Equal(new Vector2(4.0f, -8.5f), scroll.ScrollDelta);
    }

    [Fact]
    public void CollectionEventsRetainAuthoredIdAndRowKey()
    {
        var init = new UIEventInit(
            EventType: "click",
            Target: MakeElement(3, 1),
            CurrentTarget: MakeElement(3, 1),
            DispatchPhase: UIDispatchPhase.Target,
            Bubbles: true,
            Cancelable: true,
            Composed: true,
            IsTrusted: true,
            Frame: 2,
            Sequence: 5,
            Window: 7,
            Modifiers: UIActionModifiers.None,
            AuthoredId: "field-value",
            CollectionView: MakeElement(42, 3),
            CollectionKey: new UICollectionKey(UICollectionKeyKind.Text, 0, "original-row"),
            Subject: 0
        );
        byte[] bytes = UIEventCodec.Write(new UIEvent(in init));

        UIEvent decoded = UIEventCodec.Read(bytes);
        Assert.Equal("field-value", decoded.AuthoredId);
        Assert.Equal(MakeElement(42, 3), decoded.CollectionView);
        Assert.Equal(new UICollectionKey(UICollectionKeyKind.Text, 0, "original-row"), decoded.CollectionKey);

        BinaryPrimitives.WriteUInt32LittleEndian(bytes.AsSpan(116, 4), 4096);
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(bytes));
    }

    [Fact]
    public void MalformedEventHeadersAndTailPayloadsAreRejected()
    {
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(new byte[UIEventCodec.HeaderSize - 1]));

        byte[] valid = UIEventCodec.Write(new UIEvent("click", bubbles: true, cancelable: true));

        byte[] nonZeroReserved = (byte[])valid.Clone();
        BinaryPrimitives.WriteUInt32LittleEndian(nonZeroReserved.AsSpan(164, 4), 1);
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(nonZeroReserved));

        byte[] invalidFlags = (byte[])valid.Clone();
        invalidFlags[160] = 0x80;
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(invalidFlags));

        byte[] invalidPhase = (byte[])valid.Clone();
        invalidPhase[161] = 9;
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(invalidPhase));

        byte[] invalidDetail = (byte[])valid.Clone();
        invalidDetail[162] = 99;
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(invalidDetail));

        byte[] invalidUtf8 = (byte[])valid.Clone();
        invalidUtf8[UIEventCodec.HeaderSize] = 0xFF;
        invalidUtf8[UIEventCodec.HeaderSize + 1] = 0xFE;
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(invalidUtf8));

        var wheelInit = BaseInit("wheel", true, true, true);
        byte[] badWheel = UIEventCodec.Write(new WheelEvent(in wheelInit, 1, 2, UIWheelDeltaMode.Pixel, 3, 4));
        BinaryPrimitives.WriteUInt32LittleEndian(badWheel.AsSpan(128, 4), 0x7f800000u);
        Assert.Throws<InvalidDataException>(() => UIEventCodec.Read(badWheel));
    }

    [Fact]
    public void ValueCodecRoundTripsAllVariantsAndRejectsTrailingBytes()
    {
        UIValue[] values =
        [
            UIValue.None.Instance,
            new UIValue.Boolean(true),
            new UIValue.Integer(-42),
            new UIValue.Number(3.5),
            new UIValue.Text("café 樹"),
            new UIValue.Color(new Color(0.25f, 0.5f, 0.75f, 1.0f)),
            new UIValue.AssetId(Guid.Parse("12345678-9abc-def0-1234-56789abcdef0")),
            new UIValue.CollectionKey(new UICollectionKey(UICollectionKeyKind.Text, 0, "row-a")),
            new UIValue.CollectionKeys(
                ImmutableArray.Create(
                    new UICollectionKey(UICollectionKeyKind.Integer, 7, string.Empty),
                    new UICollectionKey(UICollectionKeyKind.Text, 0, "b")
                )
            ),
            new UIValue.Vec2(new Vector2(1.5f, -2.5f)),
            new UIValue.Vec3(new Vector3(1, 2, 3)),
            new UIValue.Vec4(new Vector4(1, 2, 3, 4)),
        ];

        foreach (UIValue expected in values)
        {
            byte[] encoded = UIValueCodec.EncodeValue(expected);
            UIValue actual = UIValueCodec.DecodeValue(encoded);
            if (expected is UIValue.CollectionKeys ek && actual is UIValue.CollectionKeys ak)
                Assert.Equal(ek.Values, ak.Values);
            else
                Assert.Equal(expected, actual);

            byte[] withTrailing = [.. encoded, 0];
            Assert.Throws<InvalidDataException>(() => UIValueCodec.DecodeValue(withTrailing));
        }

        Assert.Throws<ArgumentException>(() => UIValueCodec.EncodeValue(new UIValue.Number(double.NaN)));
    }

    private static UIEventInit BaseInit(
        string eventType,
        bool bubbles,
        bool cancelable,
        bool composed,
        UIActionModifiers modifiers = UIActionModifiers.None,
        UIDispatchPhase phase = UIDispatchPhase.Target,
        Vector2? scrollDelta = null
    ) =>
        new(
            EventType: eventType,
            Target: MakeElement(3, 1),
            CurrentTarget: MakeElement(3, 1),
            DispatchPhase: phase,
            Bubbles: bubbles,
            Cancelable: cancelable,
            Composed: composed,
            IsTrusted: true,
            Frame: 1,
            Sequence: 1,
            Window: 7,
            Modifiers: modifiers,
            AuthoredId: string.Empty,
            CollectionView: null,
            CollectionKey: null,
            Subject: 0,
            ScrollDelta: scrollDelta
        );

    private static ulong EntityBits(uint index, uint generation) => ((ulong)generation << 32) | index;

    private static Element MakeElement(uint index, uint generation) => new(new Entity(EntityBits(index, generation)));
}
