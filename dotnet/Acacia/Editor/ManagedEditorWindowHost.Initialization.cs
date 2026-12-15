using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorWindowHost
{
    private bool initializing;
    private readonly HashSet<string> closedDuringInitialization = new(StringComparer.Ordinal);
    private readonly List<OpenWindowState> initializationOpenOrder = new();

    internal void BeginInitialization()
    {
        initializing = true;
        closedDuringInitialization.Clear();
        initializationOpenOrder.Clear();
    }

    private EditorWindow RecordInitializationOpen(EditorWindow window)
    {
        if (initializing)
        {
            var open = openWindows.Values.FirstOrDefault(entry => ReferenceEquals(entry.Window, window));
            if (open is not null && !initializationOpenOrder.Contains(open))
                initializationOpenOrder.Add(open);
        }
        return window;
    }

    internal EditorWindow? RestorationTarget(string id, string declarationId, Type type)
    {
        if (openWindows.TryGetValue(id, out var exact) && exact.Window.GetType() == type)
            return exact.Window;
        if (
            registrations.TryGetValue(declarationId, out var registration)
            && registration.Descriptor.Instances == EditorWindowInstances.Single
        )
            return openWindows
                .Values.FirstOrDefault(open => open.DeclarationId == declarationId && open.Window.GetType() == type)
                ?.Window;
        return null;
    }

    internal void StageRestored(string id, string declarationId, EditorWindow? window)
    {
        if (window is null || openWindows.Values.Any(open => ReferenceEquals(open.Window, window)))
            return;
        if (closedDuringInitialization.Contains(id))
            return;
        if (
            registrations.TryGetValue(declarationId, out var registration)
            && !registration.WindowType.IsInstanceOfType(window)
        )
            return;
        if (
            registration?.Descriptor.Instances == EditorWindowInstances.Single
            && closedDuringInitialization.Contains(declarationId)
        )
            return;
        if (openWindows.ContainsKey(id))
            return;
        Show(id, declarationId, window);
        if (registration is not null)
            NormalizeInitialization(registration);
    }

    // Runtime factories may be registered by CodeInitializing. Reconcile
    // staged instances when their registration becomes available, before Open.
    private void NormalizeInitialization(ManagedWindowRegistration registration)
    {
        if (!initializing)
            return;
        string id = registration.Descriptor.Id;
        var matching = openWindows
            .Where(entry => entry.Value.DeclarationId == id)
            .OrderBy(entry => entry.Value.Instance)
            .ToArray();
        var retained = false;
        foreach (var (instanceId, open) in matching)
        {
            if (
                !registration.WindowType.IsInstanceOfType(open.Window)
                || (retained && registration.Descriptor.Instances == EditorWindowInstances.Single)
            )
            {
                openWindows.Remove(instanceId);
                continue;
            }
            retained = true;
            if (registration.Descriptor.Instances == EditorWindowInstances.Single && instanceId != id)
            {
                openWindows.Remove(instanceId);
                openWindows[id] = open;
            }
        }
    }

    internal void CompleteInitialization()
    {
        foreach (var registration in registrations.Values)
            NormalizeInitialization(registration);
        foreach (
            var id in openWindows
                .Where(entry => !registrations.ContainsKey(entry.Value.DeclarationId))
                .Select(entry => entry.Key)
                .ToArray()
        )
            openWindows.Remove(id);
        var opening = openWindows
            .OrderBy(entry =>
            {
                int index = initializationOpenOrder.IndexOf(entry.Value);
                return index < 0 ? int.MaxValue : index;
            })
            .ToArray();
        initializing = false;
        closedDuringInitialization.Clear();
        initializationOpenOrder.Clear();
        foreach (var (id, open) in opening)
        {
            if (open.Enabled || !openWindows.TryGetValue(id, out var current) || !ReferenceEquals(open, current))
                continue;
            try
            {
                Enable(id, open);
            }
            catch (Exception error)
            {
                EditorReports.Error($"Acacia editor window '{id}' failed to reopen: {error}");
            }
        }
    }
}
