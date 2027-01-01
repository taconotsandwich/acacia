namespace Acacia.Engine.Persistence;

/// <summary>Why a persistence call failed.</summary>
public enum PersistenceError : byte
{
    /// <summary>This thread reaches no persistence store.</summary>
    Unavailable = 0,

    /// <summary>The world holds no persistence store.</summary>
    NotConfigured = 1,

    /// <summary>The storage below the store failed.</summary>
    IO = 2,

    /// <summary>A storage key is empty, absolute, or leaves the store's root.</summary>
    InvalidKey = 3,

    /// <summary>A slot name is not 1 to 64 characters of a-z, 0-9, '-' and '_'.</summary>
    InvalidSlotName = 4,

    /// <summary>The store already keeps as many slots as it may.</summary>
    SlotLimitReached = 5,

    /// <summary>Stored data is malformed, corrupted, or fails its protection checks.</summary>
    InvalidData = 6,

    /// <summary>The store refused an argument.</summary>
    InvalidArgument = 7,

    /// <summary>A save or options value could not be written to or read from its stored form.</summary>
    Serialization = 8,

    /// <summary>A save or options type is not registered.</summary>
    NotRegistered = 9,

    /// <summary>The platform does not support protected persistence.</summary>
    ProtectionUnsupported = 10,

    /// <summary>A flush gave up before the store finished.</summary>
    FlushTimedOut = 11,

    /// <summary>The store's worker failed while it ran the operation.</summary>
    WorkerPanicked = 12,
}
