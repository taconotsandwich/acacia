// Auto-generated from the canonical acacia-ui-api ABI manifest.
namespace Acacia.Engine.UI;
internal static class UiAbi
{
    internal const uint Schema = 1;
    internal static class UiStringRef
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @offset = 0;
        internal const int @byte_len = 4;
    }
    internal static class UiSliceRef
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @offset = 0;
        internal const int @count = 4;
    }
    internal static class UiPropertyId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiKeywordId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiActionId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiStateId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiBindingId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiCollectionId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiCollectionFieldId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiDocumentInstanceId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UiPointerId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UiCommandId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UiActionCursor
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UiElementId
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @slot = 0;
        internal const int @generation = 8;
        internal const int @reserved = 12;
    }
    internal static class UiElementRect
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @window = 0;
        internal const int @x = 8;
        internal const int @y = 12;
        internal const int @width = 16;
        internal const int @height = 20;
    }
    internal static class UiHitTestResult
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @window = 0;
        internal const int @element = 8;
        internal const int @window_x = 32;
        internal const int @window_y = 36;
        internal const int @local_x = 40;
        internal const int @local_y = 44;
    }
    internal static class UiCollectionKeyKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Integer = 0;
        internal const uint Text = 1;
    }
    internal static class UiCollectionKey
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @kind = 0;
        internal const int @integer = 8;
        internal const int @text = 16;
    }
    internal static class UiValueKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Boolean = 1;
        internal const uint Integer = 2;
        internal const uint Number = 3;
        internal const uint Text = 4;
        internal const uint Color = 5;
        internal const uint AssetId = 6;
        internal const uint CollectionKey = 7;
        internal const uint CollectionKeys = 8;
    }
    internal static class UiValue
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint None = 0;
        internal const uint Boolean = 1;
        internal const uint Integer = 2;
        internal const uint Number = 3;
        internal const uint Text = 4;
        internal const uint Color = 5;
        internal const uint AssetId = 6;
        internal const uint CollectionKey = 7;
        internal const uint CollectionKeys = 8;
    }
    internal static class UiPointerType
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Mouse = 0;
        internal const uint Touch = 1;
        internal const uint Pen = 2;
    }
    internal static class UiPointerButton
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Primary = 1;
        internal const uint Secondary = 2;
        internal const uint Auxiliary = 3;
        internal const uint Back = 4;
        internal const uint Forward = 5;
    }
    internal static class UiPointerButtons
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiActionModifiers
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UiPointerFacts
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @pointer = 0;
        internal const int @pointer_type = 8;
        internal const int @button = 12;
        internal const int @buttons = 16;
        internal const int @window_x = 20;
        internal const int @window_y = 24;
        internal const int @delta_x = 28;
        internal const int @delta_y = 32;
        internal const int @pressure = 36;
        internal const int @click_count = 40;
    }
    internal static class UiFocusDirection
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Next = 0;
        internal const uint Previous = 1;
        internal const uint Left = 2;
        internal const uint Right = 3;
        internal const uint Up = 4;
        internal const uint Down = 5;
    }
    internal static class UiScrollAlignment
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Start = 0;
        internal const uint Center = 1;
        internal const uint End = 2;
        internal const uint Nearest = 3;
    }
    internal static class UiSelectionMode
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Single = 1;
        internal const uint Multiple = 2;
    }
    internal static class UiPopupSide
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Top = 0;
        internal const uint Right = 1;
        internal const uint Bottom = 2;
        internal const uint Left = 3;
    }
    internal static class UiPopupAlignment
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Start = 0;
        internal const uint Center = 1;
        internal const uint End = 2;
    }
    internal static class UiPopupPlacement
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @side = 0;
        internal const int @alignment = 4;
        internal const int @offset = 8;
    }
    internal static class UiPopupReason
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Programmatic = 0;
        internal const uint Invoke = 1;
        internal const uint ContextPointer = 2;
        internal const uint Focus = 3;
        internal const uint Hover = 4;
        internal const uint Submit = 5;
        internal const uint Cancel = 6;
        internal const uint ClickAway = 7;
        internal const uint Escape = 8;
        internal const uint FocusLost = 9;
        internal const uint OwnerUnmounted = 10;
        internal const uint Replaced = 11;
    }
    internal static class UiLengthPercentageUnit
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Px = 0;
        internal const uint Percent = 1;
        internal const uint Em = 2;
        internal const uint Rem = 3;
        internal const uint Vw = 4;
        internal const uint Vh = 5;
        internal const uint Vmin = 6;
        internal const uint Vmax = 7;
    }
    internal static class UiLengthPercentage
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @value = 0;
        internal const int @unit = 4;
    }
    internal static class UiAngle
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const int @radians = 0;
    }
    internal static class UiDuration
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const int @seconds = 0;
    }
    internal static class UiPosition2
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 8;
    }
    internal static class UiEdgeSizes
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @top = 0;
        internal const int @right = 8;
        internal const int @bottom = 16;
        internal const int @left = 24;
    }
    internal static class UiCornerRadii
    {
        internal const int Size = 64;
        internal const int Align = 4;
        internal const int @top_left = 0;
        internal const int @top_right = 16;
        internal const int @bottom_right = 32;
        internal const int @bottom_left = 48;
    }
    internal static class UiShadow
    {
        internal const int Size = 52;
        internal const int Align = 4;
        internal const int @offset_x = 0;
        internal const int @offset_y = 8;
        internal const int @blur = 16;
        internal const int @spread = 24;
        internal const int @color = 32;
        internal const int @inset = 48;
    }
    internal static class UiRadialGradientShape
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Circle = 0;
        internal const uint Ellipse = 1;
    }
    internal static class UiGradientRadial
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int @shape = 0;
        internal const int @position = 4;
    }
    internal static class UiGradientKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Linear = 0;
        internal const uint Radial = 1;
    }
    internal static class UiGradientGeometry
    {
        internal const int Size = 24;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Linear = 0;
        internal const uint Radial = 1;
    }
    internal static class UiGradientStop
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @color = 0;
        internal const int @position = 16;
    }
    internal static class UiGradient
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @geometry = 0;
        internal const int @stops = 24;
    }
    internal static class UiFillRule
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint NonZero = 0;
        internal const uint EvenOdd = 1;
    }
    internal static class UiClipInset
    {
        internal const int Size = 96;
        internal const int Align = 4;
        internal const int @edges = 0;
        internal const int @radii = 32;
    }
    internal static class UiClipCircle
    {
        internal const int Size = 24;
        internal const int Align = 4;
        internal const int @radius = 0;
        internal const int @position = 8;
    }
    internal static class UiClipEllipse
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @radii = 0;
        internal const int @position = 16;
    }
    internal static class UiClipPolygon
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @points = 0;
        internal const int @fill_rule = 8;
    }
    internal static class UiClipPathKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Inset = 1;
        internal const uint Circle = 2;
        internal const uint Ellipse = 3;
        internal const uint Polygon = 4;
    }
    internal static class UiClipPath
    {
        internal const int Size = 100;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint None = 0;
        internal const uint Inset = 1;
        internal const uint Circle = 2;
        internal const uint Ellipse = 3;
        internal const uint Polygon = 4;
    }
    internal static class UiTransformScale
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 4;
    }
    internal static class UiTransformOpKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Translate = 0;
        internal const uint Scale = 1;
        internal const uint Rotate = 2;
    }
    internal static class UiTransformOp
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Translate = 0;
        internal const uint Scale = 1;
        internal const uint Rotate = 2;
    }
    internal static class UiTransformList
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @operations = 0;
    }
    internal static class UiFilterItemKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Blur = 0;
        internal const uint Brightness = 1;
        internal const uint Contrast = 2;
        internal const uint Grayscale = 3;
        internal const uint Opacity = 4;
        internal const uint Saturate = 5;
    }
    internal static class UiFilterItem
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Blur = 0;
        internal const uint Brightness = 1;
        internal const uint Contrast = 2;
        internal const uint Grayscale = 3;
        internal const uint Opacity = 4;
        internal const uint Saturate = 5;
    }
    internal static class UiFilterList
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @items = 0;
    }
    internal static class UiStepPosition
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint JumpStart = 0;
        internal const uint JumpEnd = 1;
        internal const uint JumpNone = 2;
        internal const uint JumpBoth = 3;
    }
    internal static class UiCubicBezier
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @x1 = 0;
        internal const int @y1 = 4;
        internal const int @x2 = 8;
        internal const int @y2 = 12;
    }
    internal static class UiSteps
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @count = 0;
        internal const int @position = 4;
    }
    internal static class UiTimingFunctionKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Linear = 0;
        internal const uint Ease = 1;
        internal const uint EaseIn = 2;
        internal const uint EaseOut = 3;
        internal const uint EaseInOut = 4;
        internal const uint CubicBezier = 5;
        internal const uint Steps = 6;
    }
    internal static class UiTimingFunction
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Linear = 0;
        internal const uint Ease = 1;
        internal const uint EaseIn = 2;
        internal const uint EaseOut = 3;
        internal const uint EaseInOut = 4;
        internal const uint CubicBezier = 5;
        internal const uint Steps = 6;
    }
    internal static class UiTrackRepeatKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Count = 0;
        internal const uint AutoFill = 1;
        internal const uint AutoFit = 2;
    }
    internal static class UiTrackRepeat
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Count = 0;
        internal const uint AutoFill = 1;
        internal const uint AutoFit = 2;
    }
    internal static class UiTrackKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Auto = 0;
        internal const uint MinContent = 1;
        internal const uint MaxContent = 2;
        internal const uint Length = 3;
        internal const uint Fraction = 4;
        internal const uint MinMax = 5;
        internal const uint FitContent = 6;
        internal const uint Repeat = 7;
    }
    internal static class UiTrack
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @kind = 0;
        internal const int @value = 4;
        internal const int @scalar = 12;
        internal const int @first_child = 16;
        internal const int @child_count = 20;
        internal const int @repeat = 24;
    }
    internal static class UiRange
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @start = 0;
        internal const int @end = 4;
        internal const int @class = 8;
    }
    internal static class UiPropertyValueKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Keyword = 0;
        internal const uint Boolean = 1;
        internal const uint Integer = 2;
        internal const uint Number = 3;
        internal const uint LengthPercentage = 4;
        internal const uint Angle = 5;
        internal const uint Duration = 6;
        internal const uint Color = 7;
        internal const uint AssetId = 8;
        internal const uint String = 9;
        internal const uint Position2 = 10;
        internal const uint TrackList = 11;
        internal const uint TransformList = 12;
        internal const uint ShadowList = 13;
        internal const uint Gradient = 14;
        internal const uint ClipPath = 15;
        internal const uint FilterList = 16;
        internal const uint TimingFunctionList = 17;
        internal const uint PropertyIdList = 18;
        internal const uint AnimationNameList = 19;
        internal const uint CollectionKey = 20;
        internal const uint CollectionKeyList = 21;
        internal const uint Rect = 22;
        internal const uint Range = 23;
        internal const uint RangeList = 24;
    }
    internal static class UiPropertyValue
    {
        internal const int Size = 112;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint Keyword = 0;
        internal const uint Boolean = 1;
        internal const uint Integer = 2;
        internal const uint Number = 3;
        internal const uint LengthPercentage = 4;
        internal const uint Angle = 5;
        internal const uint Duration = 6;
        internal const uint Color = 7;
        internal const uint AssetId = 8;
        internal const uint String = 9;
        internal const uint Position2 = 10;
        internal const uint TrackList = 11;
        internal const uint TransformList = 12;
        internal const uint ShadowList = 13;
        internal const uint Gradient = 14;
        internal const uint ClipPath = 15;
        internal const uint FilterList = 16;
        internal const uint TimingFunctionList = 17;
        internal const uint PropertyIdList = 18;
        internal const uint AnimationNameList = 19;
        internal const uint CollectionKey = 20;
        internal const uint CollectionKeyList = 21;
        internal const uint Rect = 22;
        internal const uint Range = 23;
        internal const uint RangeList = 24;
    }
    internal static class UiOptionI64
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiOptionElementId
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiOptionElementRect
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiOptionCollectionKey
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiOptionLengthPercentage
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiOptionValue
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiOptionCommandError
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiOptionActionReadError
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UiBindingUpdate
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @binding = 0;
        internal const int @value = 8;
    }
    internal static class UiBindingReadback
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @binding = 0;
        internal const int @value = 8;
    }
    internal static class UiCustomStateEntry
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @state = 0;
        internal const int @enabled = 4;
    }
    internal static class UiCollectionFieldValue
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @field = 0;
        internal const int @value = 8;
    }
    internal static class UiCollectionRecord
    {
        internal const int Size = 64;
        internal const int Align = 8;
        internal const int @key = 0;
        internal const int @parent = 24;
        internal const int @fields = 56;
    }
    internal static class UiCollectionInsert
    {
        internal const int Size = 96;
        internal const int Align = 8;
        internal const int @after_key = 0;
        internal const int @record = 32;
    }
    internal static class UiCollectionUpdate
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @key = 0;
        internal const int @fields = 24;
    }
    internal static class UiCollectionMove
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @key = 0;
        internal const int @after_key = 24;
    }
    internal static class UiCollectionChangeKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Insert = 0;
        internal const uint Update = 1;
        internal const uint Move = 2;
        internal const uint Remove = 3;
        internal const uint Clear = 4;
    }
    internal static class UiCollectionChange
    {
        internal const int Size = 104;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint Insert = 0;
        internal const uint Update = 1;
        internal const uint Move = 2;
        internal const uint Remove = 3;
        internal const uint Clear = 4;
    }
    internal static class UiActionMount
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const int @mounted_generation = 0;
    }
    internal static class UiActionScroll
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @delta_x = 0;
        internal const int @delta_y = 4;
    }
    internal static class UiActionPinch
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @center_x = 0;
        internal const int @center_y = 4;
        internal const int @scale = 8;
        internal const int @rotation_radians = 12;
    }
    internal static class UiActionCommand
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @action = 0;
        internal const int @argument = 8;
    }
    internal static class UiActionDrag
    {
        internal const int Size = 120;
        internal const int Align = 8;
        internal const int @source = 0;
        internal const int @target = 16;
        internal const int @facts = 40;
        internal const int @value = 88;
    }
    internal static class UiActionPopup
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @popup = 0;
        internal const int @reason = 16;
    }
    internal static class UiActionPayloadKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Mount = 1;
        internal const uint Pointer = 2;
        internal const uint Scroll = 3;
        internal const uint Pinch = 4;
        internal const uint Focus = 5;
        internal const uint Value = 6;
        internal const uint Command = 7;
        internal const uint Drag = 8;
        internal const uint Popup = 9;
    }
    internal static class UiActionPayload
    {
        internal const int Size = 128;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint None = 0;
        internal const uint Mount = 1;
        internal const uint Pointer = 2;
        internal const uint Scroll = 3;
        internal const uint Pinch = 4;
        internal const uint Focus = 5;
        internal const uint Value = 6;
        internal const uint Command = 7;
        internal const uint Drag = 8;
        internal const uint Popup = 9;
    }
    internal static class UiActionKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Mounted = 0;
        internal const uint Unmounted = 1;
        internal const uint PointerEnter = 2;
        internal const uint PointerExit = 3;
        internal const uint PointerMove = 4;
        internal const uint PointerDown = 5;
        internal const uint PointerUp = 6;
        internal const uint PointerCancel = 7;
        internal const uint Click = 8;
        internal const uint Tap = 9;
        internal const uint Scroll = 10;
        internal const uint PanStart = 11;
        internal const uint Pan = 12;
        internal const uint PanEnd = 13;
        internal const uint PanCancel = 14;
        internal const uint PinchStart = 15;
        internal const uint Pinch = 16;
        internal const uint PinchEnd = 17;
        internal const uint PinchCancel = 18;
        internal const uint Focus = 19;
        internal const uint Blur = 20;
        internal const uint ValueChanged = 21;
        internal const uint TextChanged = 22;
        internal const uint SelectionChanged = 23;
        internal const uint Submit = 24;
        internal const uint Cancel = 25;
        internal const uint Command = 26;
        internal const uint DragStart = 27;
        internal const uint Drag = 28;
        internal const uint DragEnter = 29;
        internal const uint DragLeave = 30;
        internal const uint DragEnd = 31;
        internal const uint DragCancel = 32;
        internal const uint Drop = 33;
        internal const uint PopupOpened = 34;
        internal const uint PopupClosed = 35;
    }
    internal static class UiEventId
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Mount = 0;
        internal const uint Hover = 1;
        internal const uint Press = 2;
        internal const uint Click = 3;
        internal const uint Scroll = 4;
        internal const uint Pan = 5;
        internal const uint Pinch = 6;
        internal const uint Focus = 7;
        internal const uint Change = 8;
        internal const uint Command = 9;
        internal const uint Submit = 10;
        internal const uint Drag = 11;
        internal const uint DragOver = 12;
        internal const uint Popup = 13;
        internal const uint Key = 14;
        internal const uint Transition = 15;
        internal const uint Animation = 16;
        internal const uint Layout = 17;
        internal const uint Load = 18;
    }
    internal static class UiEventPhase
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Start = 0;
        internal const uint Update = 1;
        internal const uint End = 2;
        internal const uint Cancel = 3;
    }
    internal static class UiActionEvent
    {
        internal const int Size = 272;
        internal const int Align = 8;
        internal const int @frame = 0;
        internal const int @sequence = 8;
        internal const int @window = 16;
        internal const int @source = 24;
        internal const int @origin = 40;
        internal const int @kind = 56;
        internal const int @event = 60;
        internal const int @phase = 64;
        internal const int @subject = 68;
        internal const int @modifiers = 72;
        internal const int @payload = 80;
        internal const int @authored_id = 208;
        internal const int @collection_view = 216;
        internal const int @collection_key = 240;
    }
    internal static class UiActionCursorOverrun
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @oldest_available = 0;
        internal const int @oldest_frame = 8;
    }
    internal static class UiActionReadErrorKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint InvalidCursor = 0;
        internal const uint CursorOverrun = 1;
    }
    internal static class UiActionReadError
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint InvalidCursor = 0;
        internal const uint CursorOverrun = 1;
    }
    internal static class UiActionBatch
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @first_cursor = 0;
        internal const int @next_cursor = 8;
        internal const int @error = 16;
        internal const int @events = 48;
    }
    internal static class UiCommandCanvas
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @canvas = 8;
    }
    internal static class UiCommandFindElement
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @authored_id = 16;
    }
    internal static class UiCommandFindItem
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @view = 8;
        internal const int @key = 24;
        internal const int @authored_id = 48;
    }
    internal static class UiCommandCollection
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @collection = 16;
    }
    internal static class UiCommandStateName
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @name = 8;
    }
    internal static class UiCommandTarget
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
    }
    internal static class UiCommandTargetText
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @text = 24;
    }
    internal static class UiCommandTargetNumber
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @number = 24;
    }
    internal static class UiCommandTargetFlag
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @enabled = 24;
    }
    internal static class UiCommandTargetIndex
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @index = 24;
    }
    internal static class UiCommandTargetKey
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @key = 24;
    }
    internal static class UiCommandTargetKeys
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @keys = 24;
    }
    internal static class UiCommandTargetState
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @state = 24;
    }
    internal static class UiCommandTargetStateFlag
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @state = 24;
        internal const int @enabled = 28;
    }
    internal static class UiCommandTargetClass
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @class = 24;
        internal const int @enabled = 32;
    }
    internal static class UiCommandTargetValue
    {
        internal const int Size = 144;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @property = 24;
        internal const int @value = 32;
    }
    internal static class UiCommandTargetProperty
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @property = 24;
    }
    internal static class UiCommandWindow
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @window = 8;
    }
    internal static class UiCommandWindowDirection
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @window = 8;
        internal const int @direction = 16;
    }
    internal static class UiCommandTargetScroll
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @block = 24;
        internal const int @inline = 28;
    }
    internal static class UiCommandScrollOffset
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @x = 24;
        internal const int @y = 28;
    }
    internal static class UiCommandPopupAnchor
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @popup = 8;
        internal const int @anchor = 24;
    }
    internal static class UiCommandBindingValue
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @binding = 16;
        internal const int @value = 24;
    }
    internal static class UiCommandBinding
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @binding = 16;
    }
    internal static class UiCommandBindingUpdates
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @updates = 16;
    }
    internal static class UiCommandCollectionRecords
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @collection = 16;
        internal const int @records = 20;
    }
    internal static class UiCommandCollectionChanges
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @collection = 16;
        internal const int @changes = 20;
    }
    internal static class UiCommandHitTest
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @window = 8;
        internal const int @window_x = 16;
        internal const int @window_y = 20;
    }
    internal static class UiCommandCollectionFocus
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @key = 24;
        internal const int @local_id = 48;
    }
    internal static class UiCommandTreeKey
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @key = 24;
    }
    internal static class UiCommandTreeKeyFlag
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @key = 24;
        internal const int @expanded = 48;
    }
    internal static class UiPresentationCommandKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint TryGetText = 0;
        internal const uint TrySetText = 1;
        internal const uint TryGetNumber = 2;
        internal const uint TrySetNumber = 3;
        internal const uint TryGetChecked = 4;
        internal const uint TrySetChecked = 5;
        internal const uint TryGetSelectedIndex = 6;
        internal const uint TrySetSelectedIndex = 7;
        internal const uint TryGetSelectedKey = 8;
        internal const uint TrySetSelectedKey = 9;
        internal const uint TryGetSelectedKeys = 10;
        internal const uint TrySetSelectedKeys = 11;
        internal const uint TryGetEnabled = 12;
        internal const uint TrySetEnabled = 13;
        internal const uint TryGetVisible = 14;
        internal const uint TrySetVisible = 15;
        internal const uint TryGetState = 16;
        internal const uint TrySetState = 17;
        internal const uint TrySetClass = 18;
        internal const uint TrySetStyle = 19;
        internal const uint TryClearStyle = 20;
        internal const uint TryFocus = 21;
        internal const uint ClearFocus = 22;
        internal const uint MoveFocus = 23;
        internal const uint TryGetElementRect = 24;
        internal const uint TryScrollIntoView = 25;
        internal const uint TryOpenPopup = 26;
        internal const uint TryClosePopup = 27;
        internal const uint TrySetBinding = 28;
        internal const uint TryGetBinding = 29;
        internal const uint ApplyBindings = 30;
        internal const uint ReplaceCollection = 31;
        internal const uint ApplyCollectionDiff = 32;
        internal const uint HitTestWindow = 33;
        internal const uint TryGetDocumentInstance = 34;
        internal const uint TryFindElement = 35;
        internal const uint TryFindCollectionItem = 36;
        internal const uint TryGetCollectionCount = 37;
        internal const uint ResolveState = 38;
        internal const uint TryGetTreeExpanded = 39;
        internal const uint TrySetTreeExpanded = 40;
        internal const uint TryFocusCollectionItem = 41;
        internal const uint TrySetScrollOffset = 42;
        internal const uint TryGetFocusWithin = 43;
        internal const uint TryGet = 44;
        internal const uint TrySet = 45;
        internal const uint TryClear = 46;
    }
    internal static class UiPresentationCommand
    {
        internal const int Size = 152;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint TryGetText = 0;
        internal const uint TrySetText = 1;
        internal const uint TryGetNumber = 2;
        internal const uint TrySetNumber = 3;
        internal const uint TryGetChecked = 4;
        internal const uint TrySetChecked = 5;
        internal const uint TryGetSelectedIndex = 6;
        internal const uint TrySetSelectedIndex = 7;
        internal const uint TryGetSelectedKey = 8;
        internal const uint TrySetSelectedKey = 9;
        internal const uint TryGetSelectedKeys = 10;
        internal const uint TrySetSelectedKeys = 11;
        internal const uint TryGetEnabled = 12;
        internal const uint TrySetEnabled = 13;
        internal const uint TryGetVisible = 14;
        internal const uint TrySetVisible = 15;
        internal const uint TryGetState = 16;
        internal const uint TrySetState = 17;
        internal const uint TrySetClass = 18;
        internal const uint TrySetStyle = 19;
        internal const uint TryClearStyle = 20;
        internal const uint TryFocus = 21;
        internal const uint ClearFocus = 22;
        internal const uint MoveFocus = 23;
        internal const uint TryGetElementRect = 24;
        internal const uint TryScrollIntoView = 25;
        internal const uint TryOpenPopup = 26;
        internal const uint TryClosePopup = 27;
        internal const uint TrySetBinding = 28;
        internal const uint TryGetBinding = 29;
        internal const uint ApplyBindings = 30;
        internal const uint ReplaceCollection = 31;
        internal const uint ApplyCollectionDiff = 32;
        internal const uint HitTestWindow = 33;
        internal const uint TryGetDocumentInstance = 34;
        internal const uint TryFindElement = 35;
        internal const uint TryFindCollectionItem = 36;
        internal const uint TryGetCollectionCount = 37;
        internal const uint ResolveState = 38;
        internal const uint TryGetTreeExpanded = 39;
        internal const uint TrySetTreeExpanded = 40;
        internal const uint TryFocusCollectionItem = 41;
        internal const uint TrySetScrollOffset = 42;
        internal const uint TryGetFocusWithin = 43;
        internal const uint TryGet = 44;
        internal const uint TrySet = 45;
        internal const uint TryClear = 46;
    }
    internal static class UiCommandError
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint UnknownElement = 0;
        internal const uint StaleGeneration = 1;
        internal const uint WrongValueKind = 2;
        internal const uint PropertyNotWritable = 3;
        internal const uint TopologyMutation = 4;
        internal const uint TransactionRejected = 5;
        internal const uint UnknownProperty = 6;
        internal const uint PropertyNotReadable = 7;
    }
    internal static class UiCommandResultValueKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Value = 1;
        internal const uint Element = 2;
        internal const uint Rect = 3;
        internal const uint Boolean = 4;
        internal const uint Binding = 5;
        internal const uint HitTest = 6;
        internal const uint State = 7;
        internal const uint DocumentInstance = 8;
        internal const uint Property = 9;
    }
    internal static class UiCommandResultValue
    {
        internal const int Size = 120;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint None = 0;
        internal const uint Value = 1;
        internal const uint Element = 2;
        internal const uint Rect = 3;
        internal const uint Boolean = 4;
        internal const uint Binding = 5;
        internal const uint HitTest = 6;
        internal const uint State = 7;
        internal const uint DocumentInstance = 8;
        internal const uint Property = 9;
    }
    internal static class UiCommandResult
    {
        internal const int Size = 144;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @error = 8;
        internal const int @value = 24;
    }
    internal static class UiPresentationCommands
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @producing_frame = 0;
        internal const int @commands = 8;
    }
    internal static class UiDirectResult
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @results = 0;
    }
    internal static class UiElementSnapshot
    {
        internal const int Size = 152;
        internal const int Align = 8;
        internal const int @element = 0;
        internal const int @mounted_generation = 16;
        internal const int @enabled = 20;
        internal const int @visible = 24;
        internal const int @focus_within = 28;
        internal const int @value = 32;
        internal const int @selected_index = 64;
        internal const int @selected_keys = 80;
        internal const int @custom_states = 88;
        internal const int @bindings = 96;
        internal const int @rect = 104;
        internal const int @scroll_x = 136;
        internal const int @scroll_y = 140;
        internal const int @scroll_extent_x = 144;
        internal const int @scroll_extent_y = 148;
    }
    internal static class UiPresentationSnapshot
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @frame = 0;
        internal const int @document_instance = 8;
        internal const int @focused = 16;
        internal const int @elements = 40;
        internal const int @command_results = 48;
    }
    internal static class UiMessageRootKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint PresentationCommands = 0;
        internal const uint PresentationSnapshot = 1;
        internal const uint ActionBatch = 2;
        internal const uint DirectResult = 3;
    }
    internal static class UiAbiMessageHeader
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @schema_version = 0;
        internal const int @root_kind = 4;
        internal const int @total_byte_len = 8;
        internal const int @root_offset = 12;
        internal const int @root_byte_len = 16;
        internal const int @arena_offset = 20;
        internal const int @arena_byte_len = 24;
        internal const int @reserved = 28;
    }
    /// <summary>The payload an event carries at a phase, when that pair is published.</summary>
    internal static bool TryEventPayload(uint @event, uint phase, out uint payload)
    {
        switch ((@event, phase))
        {
            case (0, 0): payload = 1; return true;
            case (0, 2): payload = 1; return true;
            case (1, 0): payload = 2; return true;
            case (1, 1): payload = 2; return true;
            case (1, 2): payload = 2; return true;
            case (2, 0): payload = 2; return true;
            case (2, 2): payload = 2; return true;
            case (2, 3): payload = 2; return true;
            case (3, 2): payload = 2; return true;
            case (4, 1): payload = 3; return true;
            case (5, 0): payload = 2; return true;
            case (5, 1): payload = 2; return true;
            case (5, 2): payload = 2; return true;
            case (5, 3): payload = 2; return true;
            case (6, 0): payload = 4; return true;
            case (6, 1): payload = 4; return true;
            case (6, 2): payload = 4; return true;
            case (6, 3): payload = 4; return true;
            case (7, 0): payload = 5; return true;
            case (7, 2): payload = 5; return true;
            case (8, 2): payload = 6; return true;
            case (9, 2): payload = 7; return true;
            case (10, 2): payload = 7; return true;
            case (10, 3): payload = 7; return true;
            case (11, 0): payload = 8; return true;
            case (11, 1): payload = 8; return true;
            case (11, 2): payload = 8; return true;
            case (11, 3): payload = 8; return true;
            case (12, 0): payload = 8; return true;
            case (12, 2): payload = 8; return true;
            case (12, 3): payload = 8; return true;
            case (13, 0): payload = 9; return true;
            case (13, 2): payload = 9; return true;
            case (15, 0): payload = 0; return true;
            case (15, 2): payload = 0; return true;
            case (15, 3): payload = 0; return true;
            case (16, 0): payload = 0; return true;
            case (16, 2): payload = 0; return true;
            case (16, 3): payload = 0; return true;
            case (17, 2): payload = 0; return true;
            default: payload = 0; return false;
        }
    }
}

/// <summary>What a semantic UI action is about.</summary>
public enum UiEventId : uint
{
    Mount = 0,
    Hover = 1,
    Press = 2,
    Click = 3,
    Scroll = 4,
    Pan = 5,
    Pinch = 6,
    Focus = 7,
    Change = 8,
    Command = 9,
    Submit = 10,
    Drag = 11,
    DragOver = 12,
    Popup = 13,
    Key = 14,
    Transition = 15,
    Animation = 16,
    Layout = 17,
    Load = 18,
}

/// <summary>Which stage of an event an action reports.</summary>
public enum UiEventPhase : uint
{
    Start = 0,
    Update = 1,
    End = 2,
    Cancel = 3,
}

/// <summary>Why the UI refused a command.</summary>
public enum UiCommandError : uint
{
    UnknownElement = 0,
    StaleGeneration = 1,
    WrongValueKind = 2,
    PropertyNotWritable = 3,
    TopologyMutation = 4,
    TransactionRejected = 5,
    UnknownProperty = 6,
    PropertyNotReadable = 7,
}

/// <summary>Which payload a <see cref="UiPropertyValue"/> carries.</summary>
public enum UiPropertyValueKind : uint
{
    Keyword = 0,
    Boolean = 1,
    Integer = 2,
    Number = 3,
    LengthPercentage = 4,
    Angle = 5,
    Duration = 6,
    Color = 7,
    AssetId = 8,
    String = 9,
    Position2 = 10,
    TrackList = 11,
    TransformList = 12,
    ShadowList = 13,
    Gradient = 14,
    ClipPath = 15,
    FilterList = 16,
    TimingFunctionList = 17,
    PropertyIdList = 18,
    AnimationNameList = 19,
    CollectionKey = 20,
    CollectionKeyList = 21,
    Rect = 22,
    Range = 23,
    RangeList = 24,
}

/// <summary>The unit a length is expressed in. A unit whose meaning depends on the element it lands on is refused by the write rather than resolved later.</summary>
public enum UiLengthPercentageUnit : uint
{
    Px = 0,
    Percent = 1,
    Em = 2,
    Rem = 3,
    Vw = 4,
    Vh = 5,
    Vmin = 6,
    Vmax = 7,
}
