using System;
using System.Collections;
using System.Collections.Generic;

namespace Acacia.UI;

public sealed class ClassList : IReadOnlyCollection<string>
{
    private readonly VisualElement owner;
    internal ClassList(VisualElement owner)
    {
        this.owner = owner;
    }

    public int Count => owner.ClassCount;

    public void Add(string className)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(className);
        owner.AddClass(className);
    }

    public bool Remove(string className)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(className);
        if (!owner.HasClass(className))
        {
            return false;
        }

        owner.RemoveClass(className);
        return true;
    }

    public bool Contains(string className)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(className);
        return owner.HasClass(className);
    }

    public void Toggle(string className, bool enabled)
    {
        if (enabled)
        {
            Add(className);
        }
        else
        {
            Remove(className);
        }
    }

    public IEnumerator<string> GetEnumerator() => owner.EnumerateClasses().GetEnumerator();

    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
}
