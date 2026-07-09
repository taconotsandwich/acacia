using System;
using System.Collections.Generic;

namespace Acacia.UI;

/// <summary>Inline style declaration block for a retained UI element.</summary>
public sealed class Style
{
    private readonly VisualElement owner;
    private readonly Dictionary<string, string> localProperties = new(StringComparer.Ordinal);
    private readonly Dictionary<string, string> computedProperties = new(StringComparer.Ordinal);

    internal Style(VisualElement owner)
    {
        this.owner = owner;
    }

    public string? this[string property]
    {
        get => GetProperty(property);
        set => SetProperty(property, value);
    }

    public string? Width { get => GetProperty("width"); set => SetProperty("width", value); }
    public string? Height { get => GetProperty("height"); set => SetProperty("height", value); }
    public string? MinWidth { get => GetProperty("min-width"); set => SetProperty("min-width", value); }
    public string? MaxWidth { get => GetProperty("max-width"); set => SetProperty("max-width", value); }
    public string? MinHeight { get => GetProperty("min-height"); set => SetProperty("min-height", value); }
    public string? MaxHeight { get => GetProperty("max-height"); set => SetProperty("max-height", value); }
    public string? Display { get => GetProperty("display"); set => SetProperty("display", value); }
    public string? FlexDirection { get => GetProperty("flex-direction"); set => SetProperty("flex-direction", value); }
    public string? JustifyContent { get => GetProperty("justify-content"); set => SetProperty("justify-content", value); }
    public string? AlignItems { get => GetProperty("align-items"); set => SetProperty("align-items", value); }
    public string? FlexGrow { get => GetProperty("flex-grow"); set => SetProperty("flex-grow", value); }
    public string? FlexShrink { get => GetProperty("flex-shrink"); set => SetProperty("flex-shrink", value); }
    public string? FlexBasis { get => GetProperty("flex-basis"); set => SetProperty("flex-basis", value); }
    public string? FlexWrap { get => GetProperty("flex-wrap"); set => SetProperty("flex-wrap", value); }
    public string? Gap { get => GetProperty("gap"); set => SetProperty("gap", value); }
    public string? Margin { get => GetProperty("margin"); set => SetProperty("margin", value); }
    public string? Padding { get => GetProperty("padding"); set => SetProperty("padding", value); }
    public string? BorderWidth { get => GetProperty("border-width"); set => SetProperty("border-width", value); }
    public string? Overflow { get => GetProperty("overflow"); set => SetProperty("overflow", value); }
    public string? Color { get => GetProperty("color"); set => SetProperty("color", value); }
    public string? BackgroundColor { get => GetProperty("background-color"); set => SetProperty("background-color", value); }
    public string? BorderColor { get => GetProperty("border-color"); set => SetProperty("border-color", value); }
    public string? BorderRadius { get => GetProperty("border-radius"); set => SetProperty("border-radius", value); }
    public string? Opacity { get => GetProperty("opacity"); set => SetProperty("opacity", value); }
    public string? FontFamily { get => GetProperty("font-family"); set => SetProperty("font-family", value); }
    public string? FontSize { get => GetProperty("font-size"); set => SetProperty("font-size", value); }
    public string? FontWeight { get => GetProperty("font-weight"); set => SetProperty("font-weight", value); }
    public string? LineHeight { get => GetProperty("line-height"); set => SetProperty("line-height", value); }
    public string? TextAlign { get => GetProperty("text-align"); set => SetProperty("text-align", value); }
    public string? PointerEvents { get => GetProperty("pointer-events"); set => SetProperty("pointer-events", value); }
    public string? Cursor { get => GetProperty("cursor"); set => SetProperty("cursor", value); }

    public string? GetProperty(string property)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(property);
        return owner.GetStyleProperty(property);
    }

    public void SetProperty(string property, string? value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(property);
        owner.SetStyleProperty(property, value);
    }

    internal string? GetLocalProperty(string property) =>
        localProperties.TryGetValue(property, out var value) ? value : null;

    internal string? GetComputedProperty(string property) =>
        computedProperties.TryGetValue(property, out var value) ? value : null;

    internal void SetLocalProperty(string property, string? value)
    {
        if (string.IsNullOrEmpty(value))
        {
            localProperties.Remove(property);
        }
        else
        {
            localProperties[property] = value;
        }
    }

    internal void SetComputedProperty(string property, string value)
    {
        computedProperties[property] = value;
    }

    internal void ClearComputedProperties() => computedProperties.Clear();

    internal IReadOnlyDictionary<string, string> LocalProperties => localProperties;
}
