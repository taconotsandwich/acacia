// Auto-generated from the canonical acacia-ui-api ABI manifest.
namespace Acacia.Engine.UI;
internal static class UIAbi
{
    internal const uint Schema = 0;
    internal static class UIStringRef
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @offset = 0;
        internal const int @byte_len = 4;
    }
    internal static class UISliceRef
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @offset = 0;
        internal const int @count = 4;
    }
    internal static class UIPropertyId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UIKeywordId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UIActionId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UIStateId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UIBindingId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UICollectionId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UICollectionFieldId
    {
        internal const int Size = 4;
        internal const int Align = 4;
    }
    internal static class UIDocumentInstanceId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UIPointerId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UICommandId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UIActionCursor
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UIElementId
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @slot = 0;
        internal const int @generation = 8;
        internal const int @reserved = 12;
    }
    internal static class UIElementRect
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @window = 0;
        internal const int @x = 8;
        internal const int @y = 12;
        internal const int @width = 16;
        internal const int @height = 20;
    }
    internal static class UIPresentationHit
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
    internal static class UICollectionKeyKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Integer = 0;
        internal const uint Text = 1;
    }
    internal static class UICollectionKey
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @kind = 0;
        internal const int @integer = 8;
        internal const int @text = 16;
    }
    internal static class UIValueKind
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
    internal static class UIValue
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
    internal static class UIPointerType
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Mouse = 0;
        internal const uint Touch = 1;
        internal const uint Pen = 2;
        internal const uint Ray = 3;
    }
    internal static class UIPointerButton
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
    internal static class UIPointerButtons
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
    internal static class UIActionModifiers
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint AllBits = 15;
        internal const uint Shift = 1;
        internal const uint Control = 2;
        internal const uint Alt = 4;
        internal const uint Meta = 8;
    }
    internal static class UICursorIcon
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
    internal static class UIWheelDeltaMode
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Pixel = 0;
        internal const uint Line = 1;
        internal const uint Page = 2;
    }
    internal static class UIPointerFacts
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
    internal static class UIFocusDirection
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
    internal static class UIScrollAlignment
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Start = 0;
        internal const uint Center = 1;
        internal const uint End = 2;
        internal const uint Nearest = 3;
    }
    internal static class UISelectionMode
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Single = 1;
        internal const uint Multiple = 2;
    }
    internal static class UIPopupSide
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Top = 0;
        internal const uint Right = 1;
        internal const uint Bottom = 2;
        internal const uint Left = 3;
    }
    internal static class UIPopupAlignment
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Start = 0;
        internal const uint Center = 1;
        internal const uint End = 2;
    }
    internal static class UIPopupPlacement
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @side = 0;
        internal const int @alignment = 4;
        internal const int @offset = 8;
    }
    internal static class UIPopupReason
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
    internal static class UILengthPercentageUnit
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
    internal static class UILengthPercentage
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @value = 0;
        internal const int @unit = 4;
    }
    internal static class UIAngle
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const int @radians = 0;
    }
    internal static class UIDuration
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const int @seconds = 0;
    }
    internal static class UIPosition2
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 8;
    }
    internal static class UIEdgeSizes
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @top = 0;
        internal const int @right = 8;
        internal const int @bottom = 16;
        internal const int @left = 24;
    }
    internal static class UICornerRadii
    {
        internal const int Size = 64;
        internal const int Align = 4;
        internal const int @top_left = 0;
        internal const int @top_right = 16;
        internal const int @bottom_right = 32;
        internal const int @bottom_left = 48;
    }
    internal static class UIShadow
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
    internal static class UIRadialGradientShape
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Circle = 0;
        internal const uint Ellipse = 1;
    }
    internal static class UIGradientRadial
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int @shape = 0;
        internal const int @position = 4;
    }
    internal static class UIGradientConic
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int @from = 0;
        internal const int @position = 4;
    }
    internal static class UIGradientKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Linear = 0;
        internal const uint Radial = 1;
        internal const uint Conic = 2;
    }
    internal static class UIGradientGeometry
    {
        internal const int Size = 24;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Linear = 0;
        internal const uint Radial = 1;
        internal const uint Conic = 2;
    }
    internal static class UIGradientStop
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @color = 0;
        internal const int @position = 16;
    }
    internal static class UIGradient
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @geometry = 0;
        internal const int @stops = 24;
    }
    internal static class UIFillRule
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint NonZero = 0;
        internal const uint EvenOdd = 1;
    }
    internal static class UIClipInset
    {
        internal const int Size = 96;
        internal const int Align = 4;
        internal const int @edges = 0;
        internal const int @radii = 32;
    }
    internal static class UIClipCircle
    {
        internal const int Size = 24;
        internal const int Align = 4;
        internal const int @radius = 0;
        internal const int @position = 8;
    }
    internal static class UIClipEllipse
    {
        internal const int Size = 32;
        internal const int Align = 4;
        internal const int @radii = 0;
        internal const int @position = 16;
    }
    internal static class UIClipPolygon
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @points = 0;
        internal const int @fill_rule = 8;
    }
    internal static class UIClipPathKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint None = 0;
        internal const uint Inset = 1;
        internal const uint Circle = 2;
        internal const uint Ellipse = 3;
        internal const uint Polygon = 4;
    }
    internal static class UIClipPath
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
    internal static class UITransformScale
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 4;
    }
    internal static class UITransformScale3d
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 4;
        internal const int @z = 8;
    }
    internal static class UITransformRotation3d
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @x = 0;
        internal const int @y = 4;
        internal const int @z = 8;
        internal const int @radians = 12;
    }
    internal static class UITransformMatrix3d
    {
        internal const int Size = 64;
        internal const int Align = 4;
        internal const int @column0 = 0;
        internal const int @column1 = 16;
        internal const int @column2 = 32;
        internal const int @column3 = 48;
    }
    internal static class UITransformOpKind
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
    internal static class UITransformOp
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
    internal static class UITransformList
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @operations = 0;
    }
    internal static class UIDropShadow
    {
        internal const int Size = 44;
        internal const int Align = 4;
        internal const int @offset_x = 0;
        internal const int @offset_y = 8;
        internal const int @blur = 16;
        internal const int @color = 24;
        internal const int @current_color = 40;
    }
    internal static class UIFilterItemKind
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
    internal static class UIFilterItem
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
    internal static class UIFilterList
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @items = 0;
    }
    internal static class UIEase
    {
        internal const int Size = 20;
        internal const int Align = 4;
        internal const int @tag = 0;
        internal const int @a = 4;
        internal const int @b = 8;
        internal const int @c = 12;
        internal const int @d = 16;
    }
    internal static class UITrackRepeatKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Count = 0;
        internal const uint AutoFill = 1;
        internal const uint AutoFit = 2;
    }
    internal static class UITrackRepeat
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int Payload = 4;
        internal const uint Count = 0;
        internal const uint AutoFill = 1;
        internal const uint AutoFit = 2;
    }
    internal static class UITrackKind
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
    internal static class UITrack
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
    internal static class UITextRange
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @start = 0;
        internal const int @end = 4;
        internal const int @class = 8;
    }
    internal static class UIPropertyValueKind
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
    internal static class UIPropertyValue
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
    internal static class UIOptionI64
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIOptionElementId
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIOptionElementRect
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIOptionCollectionKey
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIOptionLengthPercentage
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIOptionValue
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIOptionCommandError
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIOptionActionReadError
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @present = 0;
        internal const int @reserved = 4;
        internal const int @value = 8;
    }
    internal static class UIBindingUpdate
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @binding = 0;
        internal const int @value = 8;
    }
    internal static class UIBindingReadback
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @binding = 0;
        internal const int @value = 8;
    }
    internal static class UICustomStateEntry
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @state = 0;
        internal const int @enabled = 4;
    }
    internal static class UICollectionFieldValue
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @field = 0;
        internal const int @value = 8;
    }
    internal static class UICollectionRecord
    {
        internal const int Size = 64;
        internal const int Align = 8;
        internal const int @key = 0;
        internal const int @parent = 24;
        internal const int @fields = 56;
    }
    internal static class UICollectionInsert
    {
        internal const int Size = 96;
        internal const int Align = 8;
        internal const int @after_key = 0;
        internal const int @record = 32;
    }
    internal static class UICollectionUpdate
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @key = 0;
        internal const int @fields = 24;
    }
    internal static class UICollectionMove
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @key = 0;
        internal const int @after_key = 24;
    }
    internal static class UICollectionChangeKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Insert = 0;
        internal const uint Update = 1;
        internal const uint Move = 2;
        internal const uint Remove = 3;
        internal const uint Clear = 4;
    }
    internal static class UICollectionChange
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
    internal static class UIActionMount
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const int @mounted_generation = 0;
    }
    internal static class UIActionScroll
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @delta_x = 0;
        internal const int @delta_y = 4;
    }
    internal static class UIActionPinch
    {
        internal const int Size = 16;
        internal const int Align = 4;
        internal const int @center_x = 0;
        internal const int @center_y = 4;
        internal const int @scale = 8;
        internal const int @rotation_radians = 12;
    }
    internal static class UIActionCommand
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @action = 0;
        internal const int @argument = 8;
    }
    internal static class UIActionDrag
    {
        internal const int Size = 120;
        internal const int Align = 8;
        internal const int @source = 0;
        internal const int @target = 16;
        internal const int @facts = 40;
        internal const int @value = 88;
    }
    internal static class UIActionPopup
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @popup = 0;
        internal const int @reason = 16;
    }
    internal static class UIActionWheel
    {
        internal const int Size = 64;
        internal const int Align = 8;
        internal const int @facts = 0;
        internal const int @delta_x = 48;
        internal const int @delta_y = 52;
        internal const int @delta_mode = 56;
        internal const int @reserved = 60;
    }
    internal static class UIActionPayloadKind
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
    internal static class UIActionPayload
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
    internal static class UIEventId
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
    internal static class UIEventPhase
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Start = 0;
        internal const uint Update = 1;
        internal const uint End = 2;
        internal const uint Cancel = 3;
    }
    internal static class UIDispatchPhase
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Capture = 0;
        internal const uint Target = 1;
        internal const uint Bubble = 2;
    }
    internal static class UIActionEvent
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
    internal static class UIActionCursorOverrun
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @oldest_available = 0;
        internal const int @oldest_frame = 8;
    }
    internal static class UIActionReadErrorKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint InvalidCursor = 0;
        internal const uint CursorOverrun = 1;
    }
    internal static class UIActionReadError
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int Payload = 8;
        internal const uint InvalidCursor = 0;
        internal const uint CursorOverrun = 1;
    }
    internal static class UIActionBatch
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @first_cursor = 0;
        internal const int @next_cursor = 8;
        internal const int @error = 16;
        internal const int @events = 48;
    }
    internal static class UICommandCanvas
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @canvas = 8;
    }
    internal static class UICommandFindElement
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @authored_id = 16;
    }
    internal static class UICommandFindItem
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @view = 8;
        internal const int @key = 24;
        internal const int @authored_id = 48;
    }
    internal static class UICommandCollection
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @collection = 16;
    }
    internal static class UICommandStateName
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @name = 8;
    }
    internal static class UICommandTarget
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
    }
    internal static class UICommandTargetState
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @state = 24;
    }
    internal static class UICommandTargetStateFlag
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @state = 24;
        internal const int @enabled = 28;
    }
    internal static class UICommandTargetClass
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @class = 24;
        internal const int @enabled = 32;
    }
    internal static class UICommandTargetValue
    {
        internal const int Size = 144;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @property = 24;
        internal const int @value = 32;
    }
    internal static class UICommandTargetProperty
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @property = 24;
    }
    internal static class UICommandWindow
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @window = 8;
    }
    internal static class UICommandWindowDirection
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @window = 8;
        internal const int @direction = 16;
    }
    internal static class UICommandTargetScroll
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @block = 24;
        internal const int @inline = 28;
    }
    internal static class UICommandPopupAnchor
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @popup = 8;
        internal const int @anchor = 24;
    }
    internal static class UICommandBindingValue
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @binding = 16;
        internal const int @value = 24;
    }
    internal static class UICommandBinding
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @binding = 16;
    }
    internal static class UICommandBindingUpdates
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @updates = 16;
    }
    internal static class UICommandCollectionRecords
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @collection = 16;
        internal const int @records = 20;
    }
    internal static class UICommandCollectionChanges
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @collection = 16;
        internal const int @changes = 20;
    }
    internal static class UICommandHitTest
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @window = 8;
        internal const int @window_x = 16;
        internal const int @window_y = 20;
    }
    internal static class UICommandCollectionFocus
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @key = 24;
        internal const int @local_id = 48;
    }
    internal static class UICommandTreeKey
    {
        internal const int Size = 48;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @key = 24;
    }
    internal static class UICommandTreeKeyFlag
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @key = 24;
        internal const int @expanded = 48;
    }
    internal static class UIDrawKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Path = 0;
        internal const uint Rect = 1;
        internal const uint Text = 2;
    }
    internal static class UIDrawRecord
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
    internal static class UICommandDrawList
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @records = 24;
    }
    internal static class UICommandTargetText
    {
        internal const int Size = 32;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @text = 24;
    }
    internal static class UICommandFindAll
    {
        internal const int Size = 24;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @document_instance = 8;
        internal const int @selector = 16;
    }
    internal static class UICommandListener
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
    internal static class UICommandListenerId
    {
        internal const int Size = 40;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @element = 8;
        internal const int @listener = 24;
        internal const int @host = 32;
    }
    internal static class UIListenerOptions
    {
        internal const int Size = 12;
        internal const int Align = 4;
        internal const int @capture = 0;
        internal const int @passive = 4;
        internal const int @once = 8;
    }
    internal static class UIListenerHostKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint Rust = 0;
        internal const uint Managed = 1;
    }
    internal static class UIListenerId
    {
        internal const int Size = 8;
        internal const int Align = 8;
    }
    internal static class UIPresentationCommandKind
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
        internal const uint AddEventListener = 34;
        internal const uint RemoveEventListener = 35;
    }
    internal static class UIPresentationCommand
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
        internal const uint AddEventListener = 34;
        internal const uint RemoveEventListener = 35;
    }
    internal static class UICommandError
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
    internal static class UICommandResultValueKind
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
        internal const uint Listener = 10;
    }
    internal static class UICommandResultValue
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
        internal const uint Listener = 10;
    }
    internal static class UICommandResult
    {
        internal const int Size = 144;
        internal const int Align = 8;
        internal const int @command = 0;
        internal const int @error = 8;
        internal const int @value = 24;
    }
    internal static class UIPresentationCommands
    {
        internal const int Size = 16;
        internal const int Align = 8;
        internal const int @producing_frame = 0;
        internal const int @commands = 8;
    }
    internal static class UIDirectResult
    {
        internal const int Size = 8;
        internal const int Align = 4;
        internal const int @results = 0;
    }
    internal static class UIElementSnapshot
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
    internal static class UIPresentationSnapshot
    {
        internal const int Size = 56;
        internal const int Align = 8;
        internal const int @frame = 0;
        internal const int @document_instance = 8;
        internal const int @focused = 16;
        internal const int @elements = 40;
        internal const int @command_results = 48;
    }
    internal static class UIMessageRootKind
    {
        internal const int Size = 4;
        internal const int Align = 4;
        internal const uint PresentationCommands = 0;
        internal const uint PresentationSnapshot = 1;
        internal const uint ActionBatch = 2;
        internal const uint DirectResult = 3;
    }
    internal static class UIAbiMessageHeader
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
public enum UIEventId : uint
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
public enum UIEventPhase : uint
{
    Start = 0,
    Update = 1,
    End = 2,
    Cancel = 3,
}

/// <summary>Which part of DOM dispatch delivered an action.</summary>
internal enum UIDispatchPhase : uint
{
    Capture = 0,
    Target = 1,
    Bubble = 2,
}

/// <summary>Unit of the horizontal and vertical wheel deltas.</summary>
public enum UIWheelDeltaMode : uint
{
    Pixel = 0,
    Line = 1,
    Page = 2,
}

/// <summary>Why the UI refused a command.</summary>
public enum UICommandError : uint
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

/// <summary>Which payload a <see cref="UIPropertyValue"/> carries.</summary>
internal enum UIPropertyValueKind : uint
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
public enum UILengthPercentageUnit : uint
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
public enum UIPointerType : uint
{
    Mouse = 0,
    Touch = 1,
    Pen = 2,
    Ray = 3,
}

/// <summary>The one button a pointer action is about.</summary>
public enum UIPointerButton : uint
{
    None = 0,
    Primary = 1,
    Secondary = 2,
    Auxiliary = 3,
    Back = 4,
    Forward = 5,
}

/// <summary>The shape a window's pointer takes.</summary>
internal enum UICursorIcon : uint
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
public enum UIPointerButtons : uint
{
    None = 0,
    Primary = 1u << 0,
    Secondary = 1u << 1,
    Auxiliary = 1u << 2,
    Back = 1u << 3,
    Forward = 1u << 4,
}

/// <summary>How a published UI event travels, from the engine's event table.</summary>
internal static class UIEventIdExtensions
{
    /// <summary>Whether the published event at <paramref name="phase"/> bubbles.</summary>
    public static bool Bubbles(this UIEventId id, UIEventPhase phase) => (id, phase) switch
    {
        (UIEventId.Hover, UIEventPhase.Update) => true,
        (UIEventId.Press, UIEventPhase.Start) => true,
        (UIEventId.Press, UIEventPhase.End) => true,
        (UIEventId.Press, UIEventPhase.Cancel) => true,
        (UIEventId.Click, UIEventPhase.End) => true,
        (UIEventId.Pan, UIEventPhase.Start) => true,
        (UIEventId.Pan, UIEventPhase.Update) => true,
        (UIEventId.Pan, UIEventPhase.End) => true,
        (UIEventId.Pan, UIEventPhase.Cancel) => true,
        (UIEventId.Pinch, UIEventPhase.Start) => true,
        (UIEventId.Pinch, UIEventPhase.Update) => true,
        (UIEventId.Pinch, UIEventPhase.End) => true,
        (UIEventId.Pinch, UIEventPhase.Cancel) => true,
        (UIEventId.Change, UIEventPhase.End) => true,
        (UIEventId.Command, UIEventPhase.End) => true,
        (UIEventId.Submit, UIEventPhase.End) => true,
        (UIEventId.Drag, UIEventPhase.Start) => true,
        (UIEventId.Drag, UIEventPhase.Update) => true,
        (UIEventId.Drag, UIEventPhase.End) => true,
        (UIEventId.Drag, UIEventPhase.Cancel) => true,
        (UIEventId.DragOver, UIEventPhase.Start) => true,
        (UIEventId.DragOver, UIEventPhase.Update) => true,
        (UIEventId.DragOver, UIEventPhase.End) => true,
        (UIEventId.DragOver, UIEventPhase.Cancel) => true,
        (UIEventId.Key, UIEventPhase.Start) => true,
        (UIEventId.Key, UIEventPhase.End) => true,
        (UIEventId.Key, UIEventPhase.Cancel) => true,
        (UIEventId.Transition, UIEventPhase.Start) => true,
        (UIEventId.Transition, UIEventPhase.End) => true,
        (UIEventId.Transition, UIEventPhase.Cancel) => true,
        (UIEventId.Animation, UIEventPhase.Start) => true,
        (UIEventId.Animation, UIEventPhase.Update) => true,
        (UIEventId.Animation, UIEventPhase.End) => true,
        (UIEventId.Animation, UIEventPhase.Cancel) => true,
        (UIEventId.Input, UIEventPhase.End) => true,
        (UIEventId.Input, UIEventPhase.Cancel) => true,
        (UIEventId.DoubleClick, UIEventPhase.End) => true,
        (UIEventId.ContextMenu, UIEventPhase.End) => true,
        (UIEventId.Wheel, UIEventPhase.End) => true,
        (UIEventId.FocusIn, UIEventPhase.End) => true,
        (UIEventId.FocusOut, UIEventPhase.End) => true,
        (UIEventId.Reset, UIEventPhase.End) => true,
        _ => false,
    };

    /// <summary>Whether the published event at <paramref name="phase"/> is composed.</summary>
    public static bool Composed(this UIEventId id, UIEventPhase phase) => (id, phase) switch
    {
        (UIEventId.Hover, UIEventPhase.Update) => true,
        (UIEventId.Press, UIEventPhase.Start) => true,
        (UIEventId.Press, UIEventPhase.End) => true,
        (UIEventId.Press, UIEventPhase.Cancel) => true,
        (UIEventId.Click, UIEventPhase.End) => true,
        (UIEventId.Pan, UIEventPhase.Start) => true,
        (UIEventId.Pan, UIEventPhase.Update) => true,
        (UIEventId.Pan, UIEventPhase.End) => true,
        (UIEventId.Pan, UIEventPhase.Cancel) => true,
        (UIEventId.Pinch, UIEventPhase.Start) => true,
        (UIEventId.Pinch, UIEventPhase.Update) => true,
        (UIEventId.Pinch, UIEventPhase.End) => true,
        (UIEventId.Pinch, UIEventPhase.Cancel) => true,
        (UIEventId.Focus, UIEventPhase.Start) => true,
        (UIEventId.Focus, UIEventPhase.End) => true,
        (UIEventId.Command, UIEventPhase.End) => true,
        (UIEventId.Drag, UIEventPhase.Start) => true,
        (UIEventId.Drag, UIEventPhase.Update) => true,
        (UIEventId.Drag, UIEventPhase.End) => true,
        (UIEventId.Drag, UIEventPhase.Cancel) => true,
        (UIEventId.DragOver, UIEventPhase.Start) => true,
        (UIEventId.DragOver, UIEventPhase.Update) => true,
        (UIEventId.DragOver, UIEventPhase.End) => true,
        (UIEventId.DragOver, UIEventPhase.Cancel) => true,
        (UIEventId.Key, UIEventPhase.Start) => true,
        (UIEventId.Key, UIEventPhase.End) => true,
        (UIEventId.Key, UIEventPhase.Cancel) => true,
        (UIEventId.Transition, UIEventPhase.Start) => true,
        (UIEventId.Transition, UIEventPhase.End) => true,
        (UIEventId.Transition, UIEventPhase.Cancel) => true,
        (UIEventId.Animation, UIEventPhase.Start) => true,
        (UIEventId.Animation, UIEventPhase.Update) => true,
        (UIEventId.Animation, UIEventPhase.End) => true,
        (UIEventId.Animation, UIEventPhase.Cancel) => true,
        (UIEventId.Input, UIEventPhase.End) => true,
        (UIEventId.DoubleClick, UIEventPhase.End) => true,
        (UIEventId.ContextMenu, UIEventPhase.End) => true,
        (UIEventId.Wheel, UIEventPhase.End) => true,
        (UIEventId.FocusIn, UIEventPhase.End) => true,
        (UIEventId.FocusOut, UIEventPhase.End) => true,
        _ => false,
    };

    /// <summary>Whether the published event at <paramref name="phase"/> is cancelable.</summary>
    public static bool Cancelable(this UIEventId id, UIEventPhase phase) => (id, phase) switch
    {
        (UIEventId.Click, UIEventPhase.End) => true,
        (UIEventId.Command, UIEventPhase.End) => true,
        (UIEventId.Submit, UIEventPhase.End) => true,
        (UIEventId.Key, UIEventPhase.Start) => true,
        (UIEventId.Key, UIEventPhase.End) => true,
        (UIEventId.Reset, UIEventPhase.End) => true,
        _ => false,
    };
}
