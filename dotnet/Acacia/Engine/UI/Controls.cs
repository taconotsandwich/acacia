using System;
using System.Collections;
using System.Collections.Generic;

namespace Acacia.UI.Controls;

public class Panel : VisualElement
{
    internal Panel(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public Panel()
    {
    }
}

public class Label : VisualElement
{
    internal Label(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public Label()
    {
    }
}

public class Button : VisualElement
{
    private readonly Dictionary<Action, Action<ClickEvent>> clickHandlers = new();

    internal Button(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public Button()
    {
    }

    public event Action? Clicked
    {
        add
        {
            if (value is not null)
            {
                Action<ClickEvent> handler = _ => value();
                clickHandlers[value] = handler;
                On(handler);
            }
        }
        remove
        {
            if (value is not null && clickHandlers.Remove(value, out var handler))
            {
                Off(handler);
            }
        }
    }

    internal void RaiseClicked() =>
        DispatchEvent(new ClickEvent(panel: null, this, System.Numerics.Vector2.Zero, button: 0));
}

public class TextField : VisualElement
{
    internal TextField(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public TextField()
    {
    }

    public string Value
    {
        get => Text;
        set
        {
            var previous = Value;
            var next = value ?? string.Empty;
            if (previous == next)
            {
                return;
            }

            Text = next;
            ValueChanged?.Invoke(new ChangeEvent<string>(this, previous, next));
        }
    }

    public event Action<ChangeEvent<string>>? ValueChanged;
}

public class Toggle : VisualElement
{
    private bool value;

    internal Toggle(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public Toggle()
    {
    }

    public bool Value
    {
        get => IsNativeBacked ? GetAttribute("checked") == "true" : value;
        set
        {
            var previous = Value;
            if (previous == value)
            {
                return;
            }

            this.value = value;
            SetAttribute("checked", value ? "true" : "false");
            ValueChanged?.Invoke(new ChangeEvent<bool>(this, previous, value));
        }
    }

    public event Action<ChangeEvent<bool>>? ValueChanged;
}

public class Slider : VisualElement
{
    private float value;
    private float min;
    private float max = 1.0f;

    internal Slider(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public Slider()
    {
    }

    public float Value
    {
        get => IsNativeBacked && float.TryParse(
            GetAttribute("value"),
            System.Globalization.NumberStyles.Float,
            System.Globalization.CultureInfo.InvariantCulture,
            out var nativeValue)
            ? nativeValue
            : value;
        set
        {
            var next = Math.Clamp(value, Min, Max);
            var previous = Value;
            if (Math.Abs(previous - next) <= float.Epsilon)
            {
                return;
            }

            this.value = next;
            SetAttribute("value", next.ToString(System.Globalization.CultureInfo.InvariantCulture));
            ValueChanged?.Invoke(new ChangeEvent<float>(this, previous, next));
        }
    }

    public float Min
    {
        get => min;
        set
        {
            min = value;
            if (max < min)
            {
                max = min;
                SetAttribute("max", max.ToString(System.Globalization.CultureInfo.InvariantCulture));
            }

            SetAttribute("min", value.ToString(System.Globalization.CultureInfo.InvariantCulture));
            if (this.value < min)
            {
                Value = min;
            }
        }
    }

    public float Max
    {
        get => max;
        set
        {
            max = value;
            if (min > max)
            {
                min = max;
                SetAttribute("min", min.ToString(System.Globalization.CultureInfo.InvariantCulture));
            }

            SetAttribute("max", value.ToString(System.Globalization.CultureInfo.InvariantCulture));
            if (this.value > max)
            {
                Value = max;
            }
        }
    }

    public event Action<ChangeEvent<float>>? ValueChanged;
}

public interface IItemsSource : IEnumerable
{
    int Count { get; }
}

public interface ITreeDataSource : IEnumerable
{
    IReadOnlyList<object> GetChildren(object item);
}

public class ListView : VisualElement
{
    internal ListView(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public ListView()
    {
    }

    public IItemsSource? Items { get; set; }
    public Func<object, VisualElement>? MakeItem { get; set; }
    public event Action<object>? SelectionChanged;

    public void SetSelection(object item) => SelectionChanged?.Invoke(item);
}

public sealed class ListView<T> : ListView
{
    public IReadOnlyList<T> TypedItems
    {
        get => Items is TypedItemsSource<T> source ? source.Items : Array.Empty<T>();
        set => Items = new TypedItemsSource<T>(value);
    }

    public event Action<T>? TypedSelectionChanged;

    public void SetSelection(T item)
    {
        TypedSelectionChanged?.Invoke(item);
        base.SetSelection(item!);
    }
}

public class TreeView : VisualElement
{
    internal TreeView(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public TreeView()
    {
    }

    public ITreeDataSource? Items { get; set; }
    public event Action<object>? SelectionChanged;

    public void SetSelection(object item) => SelectionChanged?.Invoke(item);
}

public sealed class TreeView<T> : TreeView
{
    public event Action<T>? TypedSelectionChanged;

    public void SetSelection(T item)
    {
        TypedSelectionChanged?.Invoke(item);
        base.SetSelection(item!);
    }
}

internal sealed class TypedItemsSource<T> : IItemsSource
{
    public TypedItemsSource(IReadOnlyList<T> items)
    {
        Items = items ?? Array.Empty<T>();
    }

    public IReadOnlyList<T> Items { get; }

    public int Count => Items.Count;

    public IEnumerator GetEnumerator() => Items.GetEnumerator();
}

/// <summary>
/// A video surface. Authorable in markup as
/// <c>&lt;Video src="intro.gif" loop="true" autoplay="true"/&gt;</c>, queryable
/// via <c>panel.Q&lt;Video&gt;("#screen")</c>.
/// </summary>
/// <remarks>
/// All playback control rides on element attributes read by the engine's
/// <c>ui_video_system</c> each frame, so no bespoke native calls are needed.
/// Only one <c>Video</c> can be presented on screen at a time in the current
/// foundational slice (the UI image pipeline has a single texture slot).
/// </remarks>
public class Video : VisualElement
{
    internal Video(ulong nativeHandle)
        : base(nativeHandle)
    {
    }

    public Video()
    {
    }

    /// <summary>Path or asset key of the video clip (currently a <c>.gif</c>).</summary>
    public string? Src
    {
        get => GetAttribute("src");
        set => SetAttribute("src", value ?? string.Empty);
    }

    /// <summary>Whether playback loops back to the start at the end of the clip.</summary>
    public bool Loop
    {
        get => GetAttribute("loop") == "true";
        set => SetAttribute("loop", value ? "true" : "false");
    }

    /// <summary>Whether playback starts automatically when the element appears.</summary>
    public bool Autoplay
    {
        get => GetAttribute("autoplay") == "true";
        set => SetAttribute("autoplay", value ? "true" : "false");
    }

    /// <summary>Playback rate multiplier (1.0 = normal speed).</summary>
    public float PlaybackSpeed
    {
        get => float.TryParse(
            GetAttribute("playback-speed"),
            System.Globalization.NumberStyles.Float,
            System.Globalization.CultureInfo.InvariantCulture,
            out var speed)
            ? speed
            : 1.0f;
        set => SetAttribute(
            "playback-speed",
            value.ToString(System.Globalization.CultureInfo.InvariantCulture));
    }

    /// <summary>Begin or resume playback.</summary>
    public void Play() => SetAttribute("data-playing", "true");

    /// <summary>Pause playback, keeping the current position.</summary>
    public void Pause() => SetAttribute("data-playing", "false");

    /// <summary>Stop playback and reset to the first frame.</summary>
    public void Stop() => SetAttribute("data-playing", "stopped");

    /// <summary>Seek to <paramref name="seconds"/> (clamped to the clip duration).</summary>
    public void Seek(float seconds) => SetAttribute(
        "data-seek",
        seconds.ToString(System.Globalization.CultureInfo.InvariantCulture));

    /// <summary>Current playback position, in seconds.</summary>
    public float Position => ParseFloat(GetAttribute("data-position"));

    /// <summary>Total clip duration, in seconds (0 until known).</summary>
    public float Duration => ParseFloat(GetAttribute("data-duration"));

    /// <summary>Playback position as a fraction in 0..1.</summary>
    public float Progress
    {
        get
        {
            var duration = Duration;
            return duration > 0f ? Math.Clamp(Position / duration, 0f, 1f) : 0f;
        }
    }

    /// <summary>Current transport state.</summary>
    public PlaybackState State => GetAttribute("data-state") switch
    {
        "playing" => PlaybackState.Playing,
        "paused" => PlaybackState.Paused,
        _ => PlaybackState.Stopped,
    };

    private static float ParseFloat(string? text) =>
        float.TryParse(
            text,
            System.Globalization.NumberStyles.Float,
            System.Globalization.CultureInfo.InvariantCulture,
            out var value)
            ? value
            : 0f;
}

/// <summary>Transport state of a <see cref="Video"/> element.</summary>
public enum PlaybackState
{
    Stopped,
    Playing,
    Paused,
}
