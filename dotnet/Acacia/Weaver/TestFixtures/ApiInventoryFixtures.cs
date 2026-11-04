using System.ComponentModel;
using System.Runtime.CompilerServices;

namespace Acacia.Weaver.TestFixtures.ApiInventory;

public sealed class ListedClass
{
    public sealed class Nested
    {
        public sealed class Deep;
    }

    internal sealed class HiddenNested;

    [EditorBrowsable(EditorBrowsableState.Never)]
    public sealed class HiddenOuter
    {
        public sealed class HiddenWithItsOuter;
    }
}

public sealed class ListedGeneric<TKey, TValue>
{
    public sealed class Nested;

    public sealed class NestedGeneric<TOther>;
}

public struct ListedStruct;

public interface IListed;

public enum ListedEnum
{
    One,
}

public delegate void ListedDelegate();

[EditorBrowsable(EditorBrowsableState.Advanced)]
public sealed class ListedAdvanced;

internal sealed class HiddenInternal;

[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class HiddenNever;

[CompilerGenerated]
public sealed class HiddenGenerated;
