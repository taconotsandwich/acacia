using System;

namespace Acacia.Engine;

/// <summary>
/// Provides named property access to an element's inline CSS styles.
/// Reading returns null when a property has not been set.
/// Writing null or empty string clears the property.
/// </summary>
public sealed class ElementStyle
{
    private readonly ulong _handle;
    internal ElementStyle(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentOutOfRangeException(nameof(handle), handle, "UI element handle must be non-zero.");
        _handle = handle;
    }

    public string? this[string property] { get => Get(property); set => Set(property, value); }

    public string? GetProperty(string property) => Get(property);

    public void SetProperty(string property, string? value) => Set(property, value);

    public string? Width          { get => Get("width");            set => Set("width", value); }
    public string? Height         { get => Get("height");           set => Set("height", value); }
    public string? MinWidth       { get => Get("min-width");        set => Set("min-width", value); }
    public string? MaxWidth       { get => Get("max-width");        set => Set("max-width", value); }
    public string? MinHeight      { get => Get("min-height");       set => Set("min-height", value); }
    public string? MaxHeight      { get => Get("max-height");       set => Set("max-height", value); }
    public string? Display        { get => Get("display");          set => Set("display", value); }
    public string? FlexDirection  { get => Get("flex-direction");   set => Set("flex-direction", value); }
    public string? JustifyContent { get => Get("justify-content");  set => Set("justify-content", value); }
    public string? AlignItems     { get => Get("align-items");      set => Set("align-items", value); }
    public string? FlexGrow       { get => Get("flex-grow");        set => Set("flex-grow", value); }
    public string? FlexShrink     { get => Get("flex-shrink");      set => Set("flex-shrink", value); }
    public string? FlexBasis      { get => Get("flex-basis");       set => Set("flex-basis", value); }
    public string? FlexWrap       { get => Get("flex-wrap");        set => Set("flex-wrap", value); }
    public string? Gap            { get => Get("gap");              set => Set("gap", value); }
    public string? Margin         { get => Get("margin");           set => Set("margin", value); }
    public string? Padding        { get => Get("padding");          set => Set("padding", value); }
    public string? BorderWidth    { get => Get("border-width");     set => Set("border-width", value); }
    public string? Overflow       { get => Get("overflow");         set => Set("overflow", value); }
    public string? Color          { get => Get("color");            set => Set("color", value); }
    public string? BackgroundColor{ get => Get("background-color"); set => Set("background-color", value); }
    public string? BorderColor    { get => Get("border-color");     set => Set("border-color", value); }
    public string? BorderRadius   { get => Get("border-radius");    set => Set("border-radius", value); }
    public string? Opacity        { get => Get("opacity");          set => Set("opacity", value); }
    public string? FontFamily     { get => Get("font-family");      set => Set("font-family", value); }
    public string? FontSize       { get => Get("font-size");        set => Set("font-size", value); }
    public string? FontWeight     { get => Get("font-weight");      set => Set("font-weight", value); }
    public string? LineHeight     { get => Get("line-height");      set => Set("line-height", value); }
    public string? TextAlign      { get => Get("text-align");       set => Set("text-align", value); }
    public string? PointerEvents  { get => Get("pointer-events");   set => Set("pointer-events", value); }
    public string? Cursor         { get => Get("cursor");           set => Set("cursor", value); }

    private string? Get(string property)
    {
        byte[] propBytes = RuntimeReferenceGuards.GetUtf8Bytes(property, nameof(property));
        unsafe
        {
            nint outPtr;
            int outLen;
            fixed (byte* ptr = propBytes)
            {
                var status = NativeMethods.acacia_ui_element_get_style(
                    _handle, (nint)ptr, propBytes.Length,
                    (nint)(&outPtr), (nint)(&outLen));
                if (status == StatusCode.ComponentNotFound) return null;
                ThrowIfFailed(status, "Failed to read UI element style");
            }
            if (outLen == 0) return null;
            string result = RuntimeReferenceGuards.GetUtf8String(new ReadOnlySpan<byte>((byte*)outPtr, outLen));
            NativeMethods.acacia_ui_free_string(outPtr, outLen);
            return result;
        }
    }

    private void Set(string property, string? value)
    {
        byte[] propBytes = RuntimeReferenceGuards.GetUtf8Bytes(property, nameof(property));
        byte[] valBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(value ?? "");
        unsafe
        {
            fixed (byte* propPtr = propBytes)
            fixed (byte* valPtr = valBytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_set_style(
                        _handle, (nint)propPtr, propBytes.Length,
                        (nint)valPtr, valBytes.Length),
                    "Failed to set UI element style");
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
