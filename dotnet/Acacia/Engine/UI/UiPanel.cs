using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using Acacia.Engine;

namespace Acacia.UI;

public sealed class UiPanel
{
    private readonly EntityRef? canvasEntity;
    private readonly List<StyleSheet> styleSheets = new();
    private readonly Dictionary<int, VisualElement> pointerCaptures = new();
    private UiDocument document = new();

    public UiPanel()
    {
        document.Root.AttachToPanel(this);
    }

    internal UiPanel(EntityRef canvasEntity)
    {
        this.canvasEntity = canvasEntity;
    }

    public UiDocument Document
    {
        get => document;
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            document.Root.DetachFromPanel();
            document = value;
            document.Root.AttachToPanel(this);
            ApplyStyles();
            SyncNativeDocument();
        }
    }

    public VisualElement Root => Document.Root;

    public VisualElement? FocusedElement { get; private set; }

    public IReadOnlyList<StyleSheet> StyleSheets => styleSheets;

    public T Q<T>(string name)
        where T : VisualElement
    {
        var result = Query<T>($"#{name}") ?? Root.Q<T>(name);
        return result ?? throw new InvalidOperationException($"UI element '{name}' was not found.");
    }

    public VisualElement? Q(string selector) => Query<VisualElement>(selector);

    public T? Query<T>(string selector)
        where T : VisualElement
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(selector);

        if (canvasEntity is not null)
        {
            var handle = QueryNative(canvasEntity.Value, selector);
            return handle == 0 ? null : VisualElement.FromNativeHandle<T>(handle);
        }

        return Root.Query<T>(selector);
    }

    public IReadOnlyList<T> QueryAll<T>(string selector)
        where T : VisualElement
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(selector);
        if (canvasEntity is not null)
        {
            throw new NotSupportedException(
                "Native canvas QueryAll requires a native query-all route; use Query for a single match.");
        }

        return Root.QueryAll<T>(selector);
    }

    public void SetStyleSheet(StyleSheet sheet)
    {
        ArgumentNullException.ThrowIfNull(sheet);
        styleSheets.Clear();
        styleSheets.Add(sheet);
        ApplyStyles();
        SyncNativeDocument();
    }

    public void AddStyleSheet(StyleSheet sheet)
    {
        ArgumentNullException.ThrowIfNull(sheet);
        styleSheets.Add(sheet);
        ApplyStyles();
        SyncNativeDocument();
    }

    public void ClearStyleSheets()
    {
        styleSheets.Clear();
        ApplyStyles();
        SyncNativeDocument();
    }

    public VisualElement? GetPointerCapture(int pointerId) =>
        pointerCaptures.TryGetValue(pointerId, out var element) ? element : null;

    public VisualElement? HitTest(Vector2 canvasPosition)
    {
        if (canvasEntity is null)
        {
            throw new NotSupportedException("Detached UI panels do not have computed layout for hit testing.");
        }

        return Acacia.Engine.UI.HitTest(canvasEntity.Value, canvasPosition);
    }

    public VisualElement? HitTestWindow(Vector2 windowPosition)
    {
        if (canvasEntity is null)
        {
            throw new NotSupportedException("Detached UI panels do not have window mapping for hit testing.");
        }

        return Acacia.Engine.UI.HitTestWindow(canvasEntity.Value, windowPosition);
    }

    public bool IsPointerOver(Vector2 windowPosition) => HitTestWindow(windowPosition) is not null;

    public void ApplyStyles()
    {
        if (canvasEntity is not null)
        {
            return;
        }

        var sheets = Document.StyleSheets.Concat(styleSheets).ToArray();
        var rules = sheets
            .SelectMany(sheet => sheet.Rules)
            .Select((rule, index) => new CompiledStyleRule(
                rule.Selector.Split(' ', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries),
                rule.Declarations,
                rule.Specificity,
                index))
            .ToArray();
        ApplyStylesToElement(Root, rules, inheritedVariables: new Dictionary<string, string>(StringComparer.Ordinal));
    }

    internal static UiPanel ForCanvas(EntityRef canvasEntity) => new(canvasEntity);

    internal void SetFocus(VisualElement element)
    {
        if (!ReferenceEquals(element.Panel, this))
        {
            throw new InvalidOperationException("Cannot focus an element that is not attached to this panel.");
        }

        FocusedElement = element;
    }

    internal void CapturePointer(int pointerId, VisualElement element)
    {
        if (!ReferenceEquals(element.Panel, this))
        {
            throw new InvalidOperationException("Cannot capture a pointer for an element that is not attached to this panel.");
        }

        pointerCaptures[pointerId] = element;
    }

    internal void ReleasePointer(int pointerId, VisualElement element)
    {
        if (pointerCaptures.TryGetValue(pointerId, out var captured)
            && ReferenceEquals(captured, element))
        {
            pointerCaptures.Remove(pointerId);
        }
    }

    internal void ClearElementInputState(VisualElement element)
    {
        if (ReferenceEquals(FocusedElement, element))
        {
            FocusedElement = null;
        }

        foreach (var capture in pointerCaptures.Where(entry => ReferenceEquals(entry.Value, element)).ToArray())
        {
            pointerCaptures.Remove(capture.Key);
        }
    }

    private void SyncNativeDocument()
    {
        if (canvasEntity is null)
        {
            return;
        }

        var markup = Document.ToMarkup(styleSheets);
        var bytes = Encoding.UTF8.GetBytes(markup);
        StatusCode status;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_ui_canvas_set_markup(
                    canvasEntity.Value.Inner,
                    (nint)ptr,
                    bytes.Length);
            }
        }

        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(NativeErrors.Describe("Failed to sync UI document", status));
        }
    }

    private static void ApplyStylesToElement(
        VisualElement element,
        IReadOnlyList<CompiledStyleRule> rules,
        IReadOnlyDictionary<string, string> inheritedVariables)
    {
        var variables = new Dictionary<string, string>(inheritedVariables, StringComparer.Ordinal);
        var propertyCandidates = new Dictionary<string, StyleCandidate>(StringComparer.Ordinal);
        var variableCandidates = new Dictionary<string, StyleCandidate>(StringComparer.Ordinal);

        foreach (var rule in rules)
        {
            if (!MatchesSelector(element, rule.SelectorParts))
            {
                continue;
            }

            foreach (var declaration in rule.Declarations)
            {
                var candidate = new StyleCandidate(
                    declaration.Value,
                    rule.Specificity,
                    rule.Order);

                if (declaration.Key.StartsWith("--", StringComparison.Ordinal))
                {
                    SetCandidate(variableCandidates, declaration.Key, candidate);
                }
                else
                {
                    SetCandidate(propertyCandidates, declaration.Key, candidate);
                }
            }
        }

        foreach (var variable in variableCandidates)
        {
            variables[variable.Key] = ResolveVariables(variable.Value.Value, variables);
        }

        element.Style.ClearComputedProperties();
        foreach (var property in propertyCandidates)
        {
            element.Style.SetComputedProperty(property.Key, ResolveVariables(property.Value.Value, variables));
        }

        foreach (var child in element.Children)
        {
            ApplyStylesToElement(child, rules, variables);
        }
    }

    private static void SetCandidate(
        Dictionary<string, StyleCandidate> candidates,
        string property,
        StyleCandidate candidate)
    {
        if (!candidates.TryGetValue(property, out var existing)
            || candidate.Specificity > existing.Specificity
            || (candidate.Specificity == existing.Specificity && candidate.Order >= existing.Order))
        {
            candidates[property] = candidate;
        }
    }

    private static bool MatchesSelector(VisualElement element, IReadOnlyList<string> parts)
    {
        if (parts.Count == 0)
        {
            return false;
        }

        if (!MatchesSimpleSelector(element, parts[parts.Count - 1]))
        {
            return false;
        }

        var ancestor = element.Parent;
        for (var i = parts.Count - 2; i >= 0; i--)
        {
            while (ancestor is not null && !MatchesSimpleSelector(ancestor, parts[i]))
            {
                ancestor = ancestor.Parent;
            }

            if (ancestor is null)
            {
                return false;
            }

            ancestor = ancestor.Parent;
        }

        return true;
    }

    private static bool MatchesSimpleSelector(VisualElement element, string selector)
    {
        selector = selector.Trim();
        if (selector.Length == 0)
        {
            return false;
        }

        if (selector == "*")
        {
            return true;
        }

        if (selector == ":root")
        {
            return element.Parent is null;
        }

        var typeEnd = selector.IndexOfAny(new[] { '#', '.', ':' });
        var type = typeEnd < 0 ? selector : selector[..typeEnd];
        if (!string.IsNullOrEmpty(type) && type != "*"
            && !string.Equals(element.GetType().Name, type, StringComparison.OrdinalIgnoreCase))
        {
            return false;
        }

        var index = Math.Max(type.Length, 0);
        while (index < selector.Length)
        {
            var marker = selector[index];
            var next = selector.IndexOfAny(new[] { '#', '.', ':' }, index + 1);
            var value = selector[(index + 1)..(next < 0 ? selector.Length : next)];
            if (string.IsNullOrWhiteSpace(value))
            {
                return false;
            }

            if (marker == '#')
            {
                if (!string.Equals(element.Name, value, StringComparison.Ordinal)
                    && !string.Equals(element.GetAttribute("id"), value, StringComparison.Ordinal))
                {
                    return false;
                }
            }
            else if (marker == '.')
            {
                if (!element.Classes.Contains(value))
                {
                    return false;
                }
            }
            else if (marker == ':')
            {
                if (value == "root")
                {
                    if (element.Parent is not null)
                    {
                        return false;
                    }
                }
                else
                {
                    return false;
                }
            }

            index = next < 0 ? selector.Length : next;
        }

        return true;
    }

    private static string ResolveVariables(string value, IReadOnlyDictionary<string, string> variables)
    {
        var result = value;
        var searchStart = 0;
        while (true)
        {
            var start = result.IndexOf("var(", searchStart, StringComparison.Ordinal);
            if (start < 0)
            {
                return result;
            }

            var end = result.IndexOf(')', start + 4);
            if (end < 0)
            {
                return result;
            }

            var expression = result[(start + 4)..end];
            var parts = expression.Split(',', 2, StringSplitOptions.TrimEntries);
            var variableName = parts[0];
            var replacement = variables.TryGetValue(variableName, out var variableValue)
                ? variableValue
                : parts.Length == 2 ? parts[1] : string.Empty;
            result = result[..start] + replacement + result[(end + 1)..];
            searchStart = start + replacement.Length;
        }
    }

    private readonly record struct StyleCandidate(
        string Value,
        int Specificity,
        int Order);

    private sealed record CompiledStyleRule(
        IReadOnlyList<string> SelectorParts,
        IReadOnlyDictionary<string, string> Declarations,
        int Specificity,
        int Order);

    private static ulong QueryNative(EntityRef canvas, string selector)
    {
        var bytes = Encoding.UTF8.GetBytes(selector);
        ulong handle;
        StatusCode status;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_ui_query_on(
                    canvas.Inner,
                    (nint)ptr,
                    bytes.Length,
                    (nint)(&handle));
            }
        }

        if (status == StatusCode.ComponentNotFound)
        {
            return 0;
        }

        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(NativeErrors.Describe("Failed to query UI element", status));
        }

        return handle;
    }
}
