// Auto-generated from the canonical acacia-ui-api ABI manifest.
namespace Acacia.Engine.UI;
internal static class UiAbi
{
    internal const uint Schema = 0;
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
        internal const uint Vec2 = 9;
        internal const uint Vec3 = 10;
        internal const uint Vec4 = 11;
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
        internal const uint Vec2 = 9;
        internal const uint Vec3 = 10;
        internal const uint Vec4 = 11;
    }
    internal static class UiPointerType
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Mouse = 0;
        internal const uint Touch = 1;
        internal const uint Pen = 2;
        internal const uint Ray = 3;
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
        internal const uint AllBits = 31;
        internal const uint Primary = 1;
        internal const uint Secondary = 2;
        internal const uint Auxiliary = 4;
        internal const uint Back = 8;
        internal const uint Forward = 16;
    }
    internal static class UiActionModifiers
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint AllBits = 15;
        internal const uint Shift = 1;
        internal const uint Control = 2;
        internal const uint Alt = 4;
        internal const uint Meta = 8;
    }
    internal static class UiCursorIcon
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Default = 0;
        internal const uint Pointer = 1;
        internal const uint Text = 2;
        internal const uint Crosshair = 3;
        internal const uint Move = 4;
        internal const uint Grab = 5;
        internal const uint Grabbing = 6;
        internal const uint NotAllowed = 7;
        internal const uint Wait = 8;
        internal const uint Progress = 9;
        internal const uint Help = 10;
        internal const uint EwResize = 11;
        internal const uint NsResize = 12;
        internal const uint NeswResize = 13;
        internal const uint NwseResize = 14;
        internal const uint ColResize = 15;
        internal const uint RowResize = 16;
        internal const uint Hidden = 17;
    }
    internal static class UiWheelDeltaMode
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Pixel = 0;
        internal const uint Line = 1;
        internal const uint Page = 2;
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
    internal static class UiGradientConic
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int @from = 0;
        internal const int @position = 4;
    }
    internal static class UiGradientKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Linear = 0;
        internal const uint Radial = 1;
        internal const uint Conic = 2;
    }
    internal static class UiGradientGeometry
    {
        internal const int Size = 24;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Linear = 0;
        internal const uint Radial = 1;
        internal const uint Conic = 2;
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
    internal static class UiTransformScale3d
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 4;
        internal const int @z = 8;
    }
    internal static class UiTransformRotation3d
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 4;
        internal const int @z = 8;
        internal const int @radians = 12;
    }
    internal static class UiTransformMatrix3d
    {
        internal const int Size = 64;
        internal const int Align = 4;
        internal const int @column0 = 0;
        internal const int @column1 = 16;
        internal const int @column2 = 32;
        internal const int @column3 = 48;
    }
    internal static class UiTransformOpKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Translate = 0;
        internal const uint Scale = 1;
        internal const uint Rotate = 2;
        internal const uint TranslateZ = 3;
        internal const uint Scale3d = 4;
        internal const uint Rotate3d = 5;
        internal const uint Perspective = 6;
        internal const uint Matrix3d = 7;
    }
    internal static class UiTransformOp
    {
        internal const int Size = 68;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Translate = 0;
        internal const uint Scale = 1;
        internal const uint Rotate = 2;
        internal const uint TranslateZ = 3;
        internal const uint Scale3d = 4;
        internal const uint Rotate3d = 5;
        internal const uint Perspective = 6;
        internal const uint Matrix3d = 7;
    }
    internal static class UiTransformList
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @operations = 0;
    }
    internal static class UiDropShadow
    {
        internal const int Size = 44;
        internal const int Align = 4;
        internal const int @offset_x = 0;
        internal const int @offset_y = 8;
        internal const int @blur = 16;
        internal const int @color = 24;
        internal const int @current_color = 40;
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
        internal const uint DropShadow = 6;
        internal const uint Sepia = 7;
        internal const uint Invert = 8;
        internal const uint HueRotate = 9;
    }
    internal static class UiFilterItem
    {
        internal const int Size = 48;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Blur = 0;
        internal const uint Brightness = 1;
        internal const uint Contrast = 2;
        internal const uint Grayscale = 3;
        internal const uint Opacity = 4;
        internal const uint Saturate = 5;
        internal const uint DropShadow = 6;
        internal const uint Sepia = 7;
        internal const uint Invert = 8;
        internal const uint HueRotate = 9;
    }
    internal static class UiFilterList
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @items = 0;
    }
    internal static class UiEase
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int @tag = 0;
        internal const int @a = 4;
        internal const int @b = 8;
        internal const int @c = 12;
        internal const int @d = 16;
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
        internal const uint Vec2 = 25;
        internal const uint Vec3 = 26;
        internal const uint Vec4 = 27;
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
        internal const uint Vec2 = 25;
        internal const uint Vec3 = 26;
        internal const uint Vec4 = 27;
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
    internal static class UiActionWheel
    {
        internal const int Size = 64;
        internal const int Align = 8;
        internal const int @facts = 0;
        internal const int @delta_x = 48;
        internal const int @delta_y = 52;
        internal const int @delta_mode = 56;
        internal const int @reserved = 60;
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
        internal const uint Wheel = 10;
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
        internal const uint Wheel = 10;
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
        internal const uint Input = 19;
        internal const uint DoubleClick = 20;
        internal const uint ContextMenu = 21;
        internal const uint Wheel = 22;
        internal const uint FocusIn = 23;
        internal const uint FocusOut = 24;
        internal const uint Reset = 25;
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
    internal static class UiDispatchPhase
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Capture = 0;
        internal const uint Target = 1;
        internal const uint Bubble = 2;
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
        internal const int @event = 56;
        internal const int @phase = 60;
        internal const int @subject = 64;
        internal const int @modifiers = 68;
        internal const int @payload = 72;
        internal const int @authored_id = 200;
        internal const int @collection_view = 208;
        internal const int @collection_key = 232;
        internal const int @dispatch_phase = 264;
        internal const int @reserved = 268;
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
    internal static class UiDrawKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Path = 0;
        internal const uint Rect = 1;
        internal const uint Text = 2;
    }
    internal static class UiDrawRecord
    {
        internal const int Size = 72;
        internal const int Align = 4;
        internal const int @kind = 0;
        internal const int @fill_rule = 4;
        internal const int @bounds = 8;
        internal const int @fill = 24;
        internal const int @stroke = 40;
        internal const int @stroke_width = 56;
        internal const int @font_size = 60;
        internal const int @data = 64;
    }
    internal static class UiCommandDrawList
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @records = 24;
    }
    internal static class UiCommandTargetText
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @text = 24;
    }
    internal static class UiCommandFindAll
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @selector = 16;
    }
    internal static class UiCommandSequence
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @sequence = 8;
    }
    internal static class UiCommandListener
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @listener = 24;
        internal const int @event = 32;
        internal const int @phase = 36;
        internal const int @host = 40;
        internal const int @options = 44;
    }
    internal static class UiCommandListenerId
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @listener = 24;
        internal const int @host = 32;
    }
    internal static class UiListenerOptions
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @capture = 0;
        internal const int @passive = 4;
        internal const int @once = 8;
    }
    internal static class UiListenerHostKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Rust = 0;
        internal const uint Managed = 1;
    }
    internal static class UiListenerId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UiPresentationCommandKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint ReadControlProperty = 0;
        internal const uint WriteControlProperty = 1;
        internal const uint ClearControlProperty = 2;
        internal const uint TryGetState = 3;
        internal const uint TrySetState = 4;
        internal const uint TrySetClass = 5;
        internal const uint TryFocus = 6;
        internal const uint ClearFocus = 7;
        internal const uint MoveFocus = 8;
        internal const uint TryScrollIntoView = 9;
        internal const uint TryOpenPopup = 10;
        internal const uint TryClosePopup = 11;
        internal const uint TrySetBinding = 12;
        internal const uint TryGetBinding = 13;
        internal const uint ApplyBindings = 14;
        internal const uint ReplaceCollection = 15;
        internal const uint ApplyCollectionDiff = 16;
        internal const uint HitTestWindow = 17;
        internal const uint TryGetDocumentInstance = 18;
        internal const uint TryFindElement = 19;
        internal const uint TryFindCollectionItem = 20;
        internal const uint TryGetCollectionCount = 21;
        internal const uint ResolveState = 22;
        internal const uint TryGetTreeExpanded = 23;
        internal const uint TrySetTreeExpanded = 24;
        internal const uint TryFocusCollectionItem = 25;
        internal const uint ReplaceDrawList = 26;
        internal const uint TryReplaceSelection = 27;
        internal const uint FindAll = 28;
        internal const uint TryOpenModal = 32;
        internal const uint PreventDefault = 33;
        internal const uint AddEventListener = 34;
        internal const uint RemoveEventListener = 35;
    }
    internal static class UiPresentationCommand
    {
        internal const int Size = 152;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint ReadControlProperty = 0;
        internal const uint WriteControlProperty = 1;
        internal const uint ClearControlProperty = 2;
        internal const uint TryGetState = 3;
        internal const uint TrySetState = 4;
        internal const uint TrySetClass = 5;
        internal const uint TryFocus = 6;
        internal const uint ClearFocus = 7;
        internal const uint MoveFocus = 8;
        internal const uint TryScrollIntoView = 9;
        internal const uint TryOpenPopup = 10;
        internal const uint TryClosePopup = 11;
        internal const uint TrySetBinding = 12;
        internal const uint TryGetBinding = 13;
        internal const uint ApplyBindings = 14;
        internal const uint ReplaceCollection = 15;
        internal const uint ApplyCollectionDiff = 16;
        internal const uint HitTestWindow = 17;
        internal const uint TryGetDocumentInstance = 18;
        internal const uint TryFindElement = 19;
        internal const uint TryFindCollectionItem = 20;
        internal const uint TryGetCollectionCount = 21;
        internal const uint ResolveState = 22;
        internal const uint TryGetTreeExpanded = 23;
        internal const uint TrySetTreeExpanded = 24;
        internal const uint TryFocusCollectionItem = 25;
        internal const uint ReplaceDrawList = 26;
        internal const uint TryReplaceSelection = 27;
        internal const uint FindAll = 28;
        internal const uint TryOpenModal = 32;
        internal const uint PreventDefault = 33;
        internal const uint AddEventListener = 34;
        internal const uint RemoveEventListener = 35;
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
        internal const uint Boolean = 3;
        internal const uint Binding = 4;
        internal const uint HitTest = 5;
        internal const uint State = 6;
        internal const uint DocumentInstance = 7;
        internal const uint Property = 8;
        internal const uint Elements = 9;
    }
    internal static class UiCommandResultValue
    {
        internal const int Size = 120;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint None = 0;
        internal const uint Value = 1;
        internal const uint Element = 2;
        internal const uint Boolean = 3;
        internal const uint Binding = 4;
        internal const uint HitTest = 5;
        internal const uint State = 6;
        internal const uint DocumentInstance = 7;
        internal const uint Property = 8;
        internal const uint Elements = 9;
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
            case (4, 2): payload = 0; return true;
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
            case (12, 1): payload = 8; return true;
            case (12, 2): payload = 8; return true;
            case (12, 3): payload = 8; return true;
            case (13, 0): payload = 9; return true;
            case (13, 2): payload = 9; return true;
            case (14, 0): payload = 6; return true;
            case (14, 2): payload = 6; return true;
            case (14, 3): payload = 6; return true;
            case (15, 0): payload = 0; return true;
            case (15, 2): payload = 0; return true;
            case (15, 3): payload = 0; return true;
            case (16, 0): payload = 0; return true;
            case (16, 1): payload = 0; return true;
            case (16, 2): payload = 0; return true;
            case (16, 3): payload = 0; return true;
            case (17, 2): payload = 0; return true;
            case (19, 2): payload = 6; return true;
            case (19, 3): payload = 6; return true;
            case (20, 2): payload = 2; return true;
            case (21, 2): payload = 2; return true;
            case (22, 2): payload = 10; return true;
            case (23, 2): payload = 5; return true;
            case (24, 2): payload = 5; return true;
            case (25, 2): payload = 0; return true;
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
    Input = 19,
    DoubleClick = 20,
    ContextMenu = 21,
    Wheel = 22,
    FocusIn = 23,
    FocusOut = 24,
    Reset = 25,
}

/// <summary>Which stage of an event an action reports.</summary>
public enum UiEventPhase : uint
{
    Start = 0,
    Update = 1,
    End = 2,
    Cancel = 3,
}

/// <summary>Which part of DOM dispatch delivered an action.</summary>
public enum UiDispatchPhase : uint
{
    Capture = 0,
    Target = 1,
    Bubble = 2,
}

/// <summary>Unit of the horizontal and vertical wheel deltas.</summary>
public enum UiWheelDeltaMode : uint
{
    Pixel = 0,
    Line = 1,
    Page = 2,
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
internal enum UiPropertyValueKind : uint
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
    Vec2 = 25,
    Vec3 = 26,
    Vec4 = 27,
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

/// <summary>Which kind of device produced a pointer action.</summary>
public enum UiPointerType : uint
{
    Mouse = 0,
    Touch = 1,
    Pen = 2,
    Ray = 3,
}

/// <summary>The one button a pointer action is about.</summary>
public enum UiPointerButton : uint
{
    None = 0,
    Primary = 1,
    Secondary = 2,
    Auxiliary = 3,
    Back = 4,
    Forward = 5,
}

/// <summary>The shape a window's pointer takes.</summary>
public enum UiCursorIcon : uint
{
    Default = 0,
    Pointer = 1,
    Text = 2,
    Crosshair = 3,
    Move = 4,
    Grab = 5,
    Grabbing = 6,
    NotAllowed = 7,
    Wait = 8,
    Progress = 9,
    Help = 10,
    EwResize = 11,
    NsResize = 12,
    NeswResize = 13,
    NwseResize = 14,
    ColResize = 15,
    RowResize = 16,
    Hidden = 17,
}

/// <summary>Every pointer button held down when an action occurred.</summary>
[Flags]
public enum UiPointerButtons : uint
{
    None = 0,
    Primary = 1u << 0,
    Secondary = 1u << 1,
    Auxiliary = 1u << 2,
    Back = 1u << 3,
    Forward = 1u << 4,
}

/// <summary>How a published UI event travels, from the engine's event table.</summary>
public static class UiEventIdExtensions
{
    /// <summary>Whether the published event at <paramref name="phase"/> bubbles.</summary>
    public static bool Bubbles(this UiEventId id, UiEventPhase phase) => (id, phase) switch
    {
        (UiEventId.Hover, UiEventPhase.Update) => true,
        (UiEventId.Press, UiEventPhase.Start) => true,
        (UiEventId.Press, UiEventPhase.End) => true,
        (UiEventId.Press, UiEventPhase.Cancel) => true,
        (UiEventId.Click, UiEventPhase.End) => true,
        (UiEventId.Pan, UiEventPhase.Start) => true,
        (UiEventId.Pan, UiEventPhase.Update) => true,
        (UiEventId.Pan, UiEventPhase.End) => true,
        (UiEventId.Pan, UiEventPhase.Cancel) => true,
        (UiEventId.Pinch, UiEventPhase.Start) => true,
        (UiEventId.Pinch, UiEventPhase.Update) => true,
        (UiEventId.Pinch, UiEventPhase.End) => true,
        (UiEventId.Pinch, UiEventPhase.Cancel) => true,
        (UiEventId.Change, UiEventPhase.End) => true,
        (UiEventId.Command, UiEventPhase.End) => true,
        (UiEventId.Submit, UiEventPhase.End) => true,
        (UiEventId.Drag, UiEventPhase.Start) => true,
        (UiEventId.Drag, UiEventPhase.Update) => true,
        (UiEventId.Drag, UiEventPhase.End) => true,
        (UiEventId.Drag, UiEventPhase.Cancel) => true,
        (UiEventId.DragOver, UiEventPhase.Start) => true,
        (UiEventId.DragOver, UiEventPhase.Update) => true,
        (UiEventId.DragOver, UiEventPhase.End) => true,
        (UiEventId.DragOver, UiEventPhase.Cancel) => true,
        (UiEventId.Key, UiEventPhase.Start) => true,
        (UiEventId.Key, UiEventPhase.End) => true,
        (UiEventId.Key, UiEventPhase.Cancel) => true,
        (UiEventId.Transition, UiEventPhase.Start) => true,
        (UiEventId.Transition, UiEventPhase.End) => true,
        (UiEventId.Transition, UiEventPhase.Cancel) => true,
        (UiEventId.Animation, UiEventPhase.Start) => true,
        (UiEventId.Animation, UiEventPhase.Update) => true,
        (UiEventId.Animation, UiEventPhase.End) => true,
        (UiEventId.Animation, UiEventPhase.Cancel) => true,
        (UiEventId.Input, UiEventPhase.End) => true,
        (UiEventId.Input, UiEventPhase.Cancel) => true,
        (UiEventId.DoubleClick, UiEventPhase.End) => true,
        (UiEventId.ContextMenu, UiEventPhase.End) => true,
        (UiEventId.Wheel, UiEventPhase.End) => true,
        (UiEventId.FocusIn, UiEventPhase.End) => true,
        (UiEventId.FocusOut, UiEventPhase.End) => true,
        (UiEventId.Reset, UiEventPhase.End) => true,
        _ => false,
    };

    /// <summary>Whether the published event at <paramref name="phase"/> is composed.</summary>
    public static bool Composed(this UiEventId id, UiEventPhase phase) => (id, phase) switch
    {
        (UiEventId.Hover, UiEventPhase.Update) => true,
        (UiEventId.Press, UiEventPhase.Start) => true,
        (UiEventId.Press, UiEventPhase.End) => true,
        (UiEventId.Press, UiEventPhase.Cancel) => true,
        (UiEventId.Click, UiEventPhase.End) => true,
        (UiEventId.Pan, UiEventPhase.Start) => true,
        (UiEventId.Pan, UiEventPhase.Update) => true,
        (UiEventId.Pan, UiEventPhase.End) => true,
        (UiEventId.Pan, UiEventPhase.Cancel) => true,
        (UiEventId.Pinch, UiEventPhase.Start) => true,
        (UiEventId.Pinch, UiEventPhase.Update) => true,
        (UiEventId.Pinch, UiEventPhase.End) => true,
        (UiEventId.Pinch, UiEventPhase.Cancel) => true,
        (UiEventId.Focus, UiEventPhase.Start) => true,
        (UiEventId.Focus, UiEventPhase.End) => true,
        (UiEventId.Command, UiEventPhase.End) => true,
        (UiEventId.Drag, UiEventPhase.Start) => true,
        (UiEventId.Drag, UiEventPhase.Update) => true,
        (UiEventId.Drag, UiEventPhase.End) => true,
        (UiEventId.Drag, UiEventPhase.Cancel) => true,
        (UiEventId.DragOver, UiEventPhase.Start) => true,
        (UiEventId.DragOver, UiEventPhase.Update) => true,
        (UiEventId.DragOver, UiEventPhase.End) => true,
        (UiEventId.DragOver, UiEventPhase.Cancel) => true,
        (UiEventId.Key, UiEventPhase.Start) => true,
        (UiEventId.Key, UiEventPhase.End) => true,
        (UiEventId.Key, UiEventPhase.Cancel) => true,
        (UiEventId.Transition, UiEventPhase.Start) => true,
        (UiEventId.Transition, UiEventPhase.End) => true,
        (UiEventId.Transition, UiEventPhase.Cancel) => true,
        (UiEventId.Animation, UiEventPhase.Start) => true,
        (UiEventId.Animation, UiEventPhase.Update) => true,
        (UiEventId.Animation, UiEventPhase.End) => true,
        (UiEventId.Animation, UiEventPhase.Cancel) => true,
        (UiEventId.Input, UiEventPhase.End) => true,
        (UiEventId.DoubleClick, UiEventPhase.End) => true,
        (UiEventId.ContextMenu, UiEventPhase.End) => true,
        (UiEventId.Wheel, UiEventPhase.End) => true,
        (UiEventId.FocusIn, UiEventPhase.End) => true,
        (UiEventId.FocusOut, UiEventPhase.End) => true,
        _ => false,
    };

    /// <summary>Whether the published event at <paramref name="phase"/> is cancelable.</summary>
    public static bool Cancelable(this UiEventId id, UiEventPhase phase) => (id, phase) switch
    {
        (UiEventId.Click, UiEventPhase.End) => true,
        (UiEventId.Command, UiEventPhase.End) => true,
        (UiEventId.Submit, UiEventPhase.End) => true,
        (UiEventId.Key, UiEventPhase.Start) => true,
        (UiEventId.Key, UiEventPhase.End) => true,
        (UiEventId.Reset, UiEventPhase.End) => true,
        _ => false,
    };
}
