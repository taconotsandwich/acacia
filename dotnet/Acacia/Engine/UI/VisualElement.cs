using System;
using System.Collections.Generic;
using System.Text;
using Acacia.Engine;

namespace Acacia.UI;

public enum UIPickingMode
{
    Position,
    Ignore,
}

/// <summary>Retained UI tree element used by runtime canvases and editor panels.</summary>
public class VisualElement
{
    private readonly List<VisualElement> children = new();
    private readonly ElementState state;
    private UiPanel? panel;
    private VisualElement? parent;
    private static readonly object NativeStateGate = new();
    private static readonly Dictionary<ulong, WeakReference<ElementState>> NativeStates = new();
    private static readonly object NativeFactoryGate = new();
    private static readonly Dictionary<Type, Func<ulong, VisualElement>> NativeFactories = new();
    private static int nativeStateAccesses;

    internal VisualElement(ulong nativeHandle)
    {
        NativeHandle = nativeHandle;
        state = GetOrCreateNativeState(nativeHandle);
        Style = new Style(this);
        Classes = new ClassList(this);
    }

    public VisualElement()
    {
        state = new ElementState();
        Style = new Style(this);
        Classes = new ClassList(this);
    }

    internal ulong NativeHandle { get; }

    public bool IsNativeBacked => NativeHandle != 0;

    public bool IsAlive => !IsNativeBacked || NativeHandle != 0;

    public string? Name
    {
        get => IsNativeBacked ? GetAttribute("name") ?? GetAttribute("id") : state.Name;
        set
        {
            state.Name = string.IsNullOrEmpty(value) ? null : value;
            SetLocalAttribute("name", value ?? string.Empty);
            if (IsNativeBacked)
            {
                NativeSetAttribute("name", value ?? string.Empty);
            }
        }
    }

    public virtual string Text
    {
        get => IsNativeBacked ? NativeGetText() : state.Text;
        set
        {
            state.Text = value ?? string.Empty;
            if (IsNativeBacked)
            {
                NativeSetText(state.Text);
            }
        }
    }

    public Style Style { get; }

    public ClassList Classes { get; }

    public bool Enabled
    {
        get => GetAttribute("disabled") is null;
        set
        {
            if (value)
            {
                RemoveAttribute("disabled");
            }
            else
            {
                SetAttribute("disabled", "true");
            }
        }
    }

    public bool Visible
    {
        get => Style.Display != "none";
        set => Style.Display = value ? null : "none";
    }

    public bool Focusable
    {
        get => GetAttribute("tabindex") is not null;
        set
        {
            if (value)
            {
                SetAttribute("tabindex", "0");
            }
            else
            {
                RemoveAttribute("tabindex");
            }
        }
    }

    public bool IsHovered => HasPseudoState(0x01);

    public bool IsActive => HasPseudoState(0x02);

    public bool IsFocused => HasPseudoState(0x04);

    public UIPickingMode PickingMode
    {
        get => string.Equals(Style.PointerEvents, "none", StringComparison.OrdinalIgnoreCase)
            ? UIPickingMode.Ignore
            : UIPickingMode.Position;
        set
        {
            Style.PointerEvents = value switch
            {
                UIPickingMode.Position => null,
                UIPickingMode.Ignore => "none",
                _ => throw new ArgumentOutOfRangeException(nameof(value), value, null),
            };
        }
    }

    public VisualElement? Parent
    {
        get => IsNativeBacked ? NativeGetParent() : parent;
        private set => parent = value;
    }

    public UiPanel? Panel => panel;

    public bool IsAttached => panel is not null;

    public IReadOnlyList<VisualElement> Children => children;

    public virtual void Add(VisualElement child)
    {
        ArgumentNullException.ThrowIfNull(child);
        for (VisualElement? ancestor = this; ancestor is not null; ancestor = ancestor.Parent)
        {
            if (ReferenceEquals(ancestor, child))
            {
                throw new InvalidOperationException("Cannot add an element as a child of itself or one of its descendants.");
            }
        }

        if (child.Parent is not null)
        {
            child.Parent.Remove(child);
        }

        child.Parent = this;
        children.Add(child);
        if (panel is not null)
        {
            child.AttachToPanel(panel);
        }
    }

    public virtual void Remove(VisualElement child)
    {
        ArgumentNullException.ThrowIfNull(child);
        if (children.Remove(child))
        {
            child.DetachFromPanel();
            child.Parent = null;
        }
    }

    public virtual void Clear()
    {
        foreach (var child in children.ToArray())
        {
            if (ReferenceEquals(child.Parent, this))
            {
                child.DetachFromPanel();
                child.Parent = null;
            }
        }

        children.Clear();
    }

    public T? Q<T>(string name) where T : VisualElement =>
        Query<T>($"#{name}") ?? QueryByName<T>(name);

    public VisualElement? Q(string selector) => Query<VisualElement>(selector);

    public IReadOnlyList<T> QueryAll<T>(string selector) where T : VisualElement
    {
        var results = new List<T>();
        QueryAllInto(selector, results);
        return results;
    }

    public T? Query<T>(string selector) where T : VisualElement
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(selector);
        return QueryFirst<T>(selector);
    }

    public void Focus()
    {
        SetAttribute("data-focus-requested", "true");
        panel?.SetFocus(this);
    }

    public void CapturePointer(int pointerId)
    {
        SetAttribute("data-capture-pointer", pointerId.ToString());
        panel?.CapturePointer(pointerId, this);
    }

    public void ReleasePointer(int pointerId)
    {
        SetAttribute("data-release-pointer", pointerId.ToString());
        panel?.ReleasePointer(pointerId, this);
    }

    public void On<TEvent>(Action<TEvent> callback)
        where TEvent : UiEvent
    {
        ArgumentNullException.ThrowIfNull(callback);
        var key = typeof(TEvent);
        if (!state.Callbacks.TryGetValue(key, out var list))
        {
            list = new List<EventCallback>();
            state.Callbacks[key] = list;
        }

        list.Add(new EventCallback(callback, uiEvent => callback((TEvent)uiEvent)));
    }

    public void Off<TEvent>(Action<TEvent> callback)
        where TEvent : UiEvent
    {
        ArgumentNullException.ThrowIfNull(callback);
        if (state.Callbacks.TryGetValue(typeof(TEvent), out var list))
        {
            list.RemoveAll(entry => entry.Source.Equals(callback));
        }
    }

    public string? GetAttribute(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return IsNativeBacked ? NativeGetAttribute(name) : GetLocalAttribute(name);
    }

    public void SetAttribute(string name, string value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        value ??= string.Empty;
        if (name == "id" || name == "name")
        {
            state.Name = string.IsNullOrEmpty(value) ? null : value;
        }

        SetLocalAttribute(name, value);
        if (IsNativeBacked)
        {
            NativeSetAttribute(name, value);
        }
    }

    public void RemoveAttribute(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        RemoveLocalAttribute(name);
        if (IsNativeBacked)
        {
            NativeSetAttribute(name, string.Empty);
        }
    }

    internal void AddClass(string className)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(className);
        if (!state.Classes.Add(className))
        {
            return;
        }

        SyncLocalClassAttribute();
        if (IsNativeBacked)
        {
            NativeAddClass(className);
        }
    }

    internal void RemoveClass(string className)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(className);
        if (state.Classes.Remove(className))
        {
            SyncLocalClassAttribute();
        }

        if (IsNativeBacked)
        {
            NativeRemoveClass(className);
        }
    }

    internal bool HasClass(string className)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(className);
        return state.Classes.Contains(className) || (IsNativeBacked && NativeHasClass(className));
    }

    internal string? GetStyleProperty(string property)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(property);
        return IsNativeBacked
            ? NativeGetStyle(property)
            : Style.GetLocalProperty(property) ?? Style.GetComputedProperty(property);
    }

    internal void SetStyleProperty(string property, string? value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(property);
        Style.SetLocalProperty(property, value);
        if (IsNativeBacked)
        {
            NativeSetStyle(property, value);
        }
    }

    internal static VisualElement FromNativeHandle(ulong handle) => new(handle);

    internal static T FromNativeHandle<T>(ulong handle)
        where T : VisualElement
    {
        if (typeof(T) == typeof(VisualElement))
        {
            return (T)new VisualElement(handle);
        }

        return (T)GetNativeFactory(typeof(T))(handle);
    }

    internal static void ClearNativeState(ulong handle)
    {
        if (handle == 0)
        {
            return;
        }

        lock (NativeStateGate)
        {
            NativeStates.Remove(handle);
        }
    }

    internal int ClassCount => state.Classes.Count;

    internal IEnumerable<string> EnumerateClasses() => state.Classes;

    internal IEnumerable<KeyValuePair<string, string>> EnumerateAttributes() => state.Attributes;

    internal void DispatchEvent(UiEvent uiEvent)
    {
        ArgumentNullException.ThrowIfNull(uiEvent);
        var ancestors = new List<VisualElement>();
        var ancestor = ParentForDispatch();
        while (ancestor is not null)
        {
            ancestors.Add(ancestor);
            ancestor = ancestor.ParentForDispatch();
        }

        for (var i = ancestors.Count - 1; i >= 0; i--)
        {
            uiEvent.Phase = UiPropagationPhase.TrickleDown;
            ancestors[i].DispatchAtCurrentTarget(uiEvent);
            if (uiEvent.IsPropagationStopped)
            {
                return;
            }
        }

        uiEvent.Phase = UiPropagationPhase.Target;
        DispatchAtCurrentTarget(uiEvent);
        if (uiEvent.IsPropagationStopped)
        {
            return;
        }

        foreach (var bubbleTarget in ancestors)
        {
            uiEvent.Phase = UiPropagationPhase.BubbleUp;
            bubbleTarget.DispatchAtCurrentTarget(uiEvent);
            if (uiEvent.IsPropagationStopped)
            {
                return;
            }
        }
    }

    internal void AttachToPanel(UiPanel ownerPanel)
    {
        ArgumentNullException.ThrowIfNull(ownerPanel);
        if (ReferenceEquals(panel, ownerPanel))
        {
            return;
        }

        DetachFromPanel();
        panel = ownerPanel;
        DispatchEvent(new UiEvent(UiEventType.Mounted, ownerPanel, this, default, default, button: 0));
        foreach (var child in children.ToArray())
        {
            if (ReferenceEquals(child.Parent, this))
            {
                child.AttachToPanel(ownerPanel);
            }
        }
    }

    internal void DetachFromPanel()
    {
        if (panel is null)
        {
            return;
        }

        var previousPanel = panel;
        foreach (var child in children.ToArray())
        {
            if (ReferenceEquals(child.Parent, this))
            {
                child.DetachFromPanel();
            }
        }

        previousPanel.ClearElementInputState(this);
        DispatchEvent(new UiEvent(UiEventType.Unmounted, previousPanel, this, default, default, button: 0));
        panel = null;
    }

    private void DispatchAtCurrentTarget(UiEvent uiEvent)
    {
        uiEvent.CurrentTarget = this;
        foreach (var callbackGroup in state.Callbacks.ToArray())
        {
            if (!callbackGroup.Key.IsAssignableFrom(uiEvent.GetType()))
            {
                continue;
            }

            foreach (var callback in callbackGroup.Value.ToArray())
            {
                callback.Invoke(uiEvent);
                if (uiEvent.IsPropagationStopped)
                {
                    return;
                }
            }
        }
    }

    private string? GetLocalAttribute(string attributeName) =>
        state.Attributes.TryGetValue(attributeName, out var value) ? value : null;

    private void SetLocalAttribute(string attributeName, string value)
    {
        if (attributeName == "class")
        {
            ReplaceLocalClasses(value);
        }
        else
        {
            state.Attributes[attributeName] = value;
        }
    }

    private void RemoveLocalAttribute(string attributeName)
    {
        state.Attributes.Remove(attributeName);
        if (attributeName == "class")
        {
            state.Classes.Clear();
        }
        else if (attributeName == "name" || attributeName == "id")
        {
            state.Name = null;
        }
    }

    private void ReplaceLocalClasses(string value)
    {
        state.Classes.Clear();
        foreach (var className in value.Split(' ', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            state.Classes.Add(className);
        }

        SyncLocalClassAttribute();
    }

    private void SyncLocalClassAttribute()
    {
        if (state.Classes.Count == 0)
        {
            state.Attributes.Remove("class");
            return;
        }

        state.Attributes["class"] = string.Join(" ", state.Classes);
    }

    private static ElementState GetOrCreateNativeState(ulong nativeHandle)
    {
        if (nativeHandle == 0)
        {
            return new ElementState();
        }

        lock (NativeStateGate)
        {
            nativeStateAccesses++;
            if (nativeStateAccesses % 128 == 0)
            {
                PruneNativeStates();
            }

            if (NativeStates.TryGetValue(nativeHandle, out var weakState)
                && weakState.TryGetTarget(out var existing))
            {
                return existing;
            }

            var created = new ElementState();
            NativeStates[nativeHandle] = new WeakReference<ElementState>(created);
            return created;
        }
    }

    private static void PruneNativeStates()
    {
        foreach (var entry in NativeStates.ToArray())
        {
            if (!entry.Value.TryGetTarget(out _))
            {
                NativeStates.Remove(entry.Key);
            }
        }
    }

    private static Func<ulong, VisualElement> GetNativeFactory(Type type)
    {
        lock (NativeFactoryGate)
        {
            if (NativeFactories.TryGetValue(type, out var factory))
            {
                return factory;
            }

            var constructor = type.GetConstructor(
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
                binder: null,
                types: new[] { typeof(ulong) },
                modifiers: null);

            if (constructor is null)
            {
                throw new InvalidOperationException(
                    $"UI control type {type.FullName} must expose an internal native-handle constructor.");
            }

            factory = handle => (VisualElement)constructor.Invoke(new object[] { handle });
            NativeFactories[type] = factory;
            return factory;
        }
    }

    private sealed class ElementState
    {
        public Dictionary<Type, List<EventCallback>> Callbacks { get; } = new();

        public Dictionary<string, string> Attributes { get; } = new(StringComparer.Ordinal);

        public HashSet<string> Classes { get; } = new(StringComparer.Ordinal);

        public string Text { get; set; } = string.Empty;

        public string? Name { get; set; }
    }

    private sealed class EventCallback
    {
        public EventCallback(Delegate source, Action<UiEvent> invoke)
        {
            Source = source;
            Invoke = invoke;
        }

        public Delegate Source { get; }

        public Action<UiEvent> Invoke { get; }
    }

    private T? QueryByName<T>(string queryName)
        where T : VisualElement
    {
        if (this is T typed && Name == queryName)
        {
            return typed;
        }

        foreach (var child in children)
        {
            var result = child.QueryByName<T>(queryName);
            if (result is not null)
            {
                return result;
            }
        }

        return null;
    }

    private T? QueryFirst<T>(string selector)
        where T : VisualElement
    {
        if (Matches(selector) && this is T typed)
        {
            return typed;
        }

        foreach (var child in children)
        {
            var result = child.QueryFirst<T>(selector);
            if (result is not null)
            {
                return result;
            }
        }

        return null;
    }

    private void QueryAllInto<T>(string selector, List<T> results)
        where T : VisualElement
    {
        if (Matches(selector) && this is T typed)
        {
            results.Add(typed);
        }

        foreach (var child in children)
        {
            child.QueryAllInto(selector, results);
        }
    }

    private bool Matches(string selector)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(selector);
        selector = selector.Trim();
        if (selector.StartsWith('#'))
        {
            return Name == selector[1..] || GetAttribute("id") == selector[1..];
        }

        if (selector.StartsWith('.'))
        {
            return Classes.Contains(selector[1..]);
        }

        return string.Equals(GetType().Name, selector, StringComparison.OrdinalIgnoreCase);
    }

    private string NativeGetText()
    {
        unsafe
        {
            nint outPtr;
            int outLen;
            var status = NativeMethods.acacia_ui_element_get_text(
                NativeHandle, (nint)(&outPtr), (nint)(&outLen));
            ThrowIfFailed(status, "Failed to read UI element text");
            return DecodeNativeTextOutput(outPtr, outLen);
        }
    }

    private void NativeSetText(string value)
    {
        var bytes = Encoding.UTF8.GetBytes(value);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_set_text(NativeHandle, (nint)ptr, bytes.Length),
                    "Failed to set UI element text");
            }
        }
    }

    private void NativeSetAttribute(string attributeName, string value)
    {
        var nameBytes = Encoding.UTF8.GetBytes(attributeName);
        var valueBytes = Encoding.UTF8.GetBytes(value);
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* valuePtr = valueBytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_set_attribute(
                        NativeHandle,
                        (nint)namePtr,
                        nameBytes.Length,
                        (nint)valuePtr,
                        valueBytes.Length),
                    "Failed to set UI element attribute");
            }
        }
    }

    private string? NativeGetAttribute(string attributeName)
    {
        var nameBytes = Encoding.UTF8.GetBytes(attributeName);
        unsafe
        {
            nint outPtr;
            int outLen;
            fixed (byte* namePtr = nameBytes)
            {
                var status = NativeMethods.acacia_ui_element_get_attribute(
                    NativeHandle,
                    (nint)namePtr,
                    nameBytes.Length,
                    (nint)(&outPtr),
                    (nint)(&outLen));
                if (status == StatusCode.ComponentNotFound)
                {
                    return null;
                }

                ThrowIfFailed(status, "Failed to read UI element attribute");
            }

            return DecodeNativeOptionalStringOutput(outPtr, outLen);
        }
    }

    private VisualElement? NativeGetParent()
    {
        unsafe
        {
            ulong handle;
            ThrowIfFailed(
                NativeMethods.acacia_ui_element_get_parent(NativeHandle, (nint)(&handle)),
                "Failed to read UI element parent");
            return handle == 0 ? null : FromNativeHandle(handle);
        }
    }

    private VisualElement? ParentForDispatch()
    {
        if (!IsNativeBacked)
        {
            return parent;
        }

        unsafe
        {
            ulong handle;
            var status = NativeMethods.acacia_ui_element_get_parent(NativeHandle, (nint)(&handle));
            if (status == StatusCode.Ok)
            {
                return handle == 0 ? null : FromNativeHandle(handle);
            }

            if (status == StatusCode.InternalError)
            {
                NativeMethods.acacia_clear_error();
                return null;
            }

            ThrowIfFailed(status, "Failed to read UI element parent");
            return null;
        }
    }

    private void NativeSetStyle(string property, string? value)
    {
        var propBytes = Encoding.UTF8.GetBytes(property);
        var valBytes = Encoding.UTF8.GetBytes(value ?? string.Empty);
        unsafe
        {
            fixed (byte* propPtr = propBytes)
            fixed (byte* valPtr = valBytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_set_style(
                        NativeHandle,
                        (nint)propPtr,
                        propBytes.Length,
                        (nint)valPtr,
                        valBytes.Length),
                    "Failed to set UI element style");
            }
        }
    }

    private string? NativeGetStyle(string property)
    {
        var propBytes = Encoding.UTF8.GetBytes(property);
        unsafe
        {
            nint outPtr;
            int outLen;
            fixed (byte* ptr = propBytes)
            {
                var status = NativeMethods.acacia_ui_element_get_style(
                    NativeHandle,
                    (nint)ptr,
                    propBytes.Length,
                    (nint)(&outPtr),
                    (nint)(&outLen));
                if (status == StatusCode.ComponentNotFound)
                {
                    return null;
                }

                ThrowIfFailed(status, "Failed to read UI element style");
            }

            return DecodeNativeOptionalStringOutput(outPtr, outLen);
        }
    }

    internal static string DecodeNativeTextOutput(nint outPtr, int outLen)
    {
        if (outPtr == 0 || outLen == 0)
        {
            return string.Empty;
        }

        unsafe
        {
            var result = Encoding.UTF8.GetString((byte*)outPtr, outLen);
            NativeMethods.acacia_ui_free_string(outPtr, outLen);
            return result;
        }
    }

    internal static string? DecodeNativeOptionalStringOutput(nint outPtr, int outLen)
    {
        if (outPtr == 0 || outLen == 0)
        {
            return null;
        }

        unsafe
        {
            var result = Encoding.UTF8.GetString((byte*)outPtr, outLen);
            NativeMethods.acacia_ui_free_string(outPtr, outLen);
            return result;
        }
    }

    private void NativeAddClass(string className)
    {
        var bytes = Encoding.UTF8.GetBytes(className);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_add_class(NativeHandle, (nint)ptr, bytes.Length),
                    "Failed to add UI element class");
            }
        }
    }

    private void NativeRemoveClass(string className)
    {
        var bytes = Encoding.UTF8.GetBytes(className);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_remove_class(NativeHandle, (nint)ptr, bytes.Length),
                    "Failed to remove UI element class");
            }
        }
    }

    private bool NativeHasClass(string className)
    {
        var bytes = Encoding.UTF8.GetBytes(className);
        unsafe
        {
            byte result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_has_class(
                        NativeHandle,
                        (nint)ptr,
                        bytes.Length,
                        (nint)(&result)),
                    "Failed to read UI element class");
            }

            return result != 0;
        }
    }

    private bool HasPseudoState(byte flag)
    {
        if (!IsNativeBacked)
        {
            return false;
        }

        unsafe
        {
            byte state;
            ThrowIfFailed(
                NativeMethods.acacia_ui_element_get_pseudo_state(NativeHandle, (nint)(&state)),
                "Failed to read UI element state");
            return (state & flag) != 0;
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
        }
    }
}
