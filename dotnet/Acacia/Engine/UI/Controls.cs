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
