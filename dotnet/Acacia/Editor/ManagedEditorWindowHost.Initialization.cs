using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorWindowHost
{
    private bool _initializing;
    private readonly HashSet<string> _closedDuringInitialization = new(StringComparer.Ordinal);
    private readonly List<OpenWindowState> _initializationOpenOrder = new();

    internal void BeginInitialization()
    {
        _initializing = true;
        _closedDuringInitialization.Clear();
        _initializationOpenOrder.Clear();
    }

    private EditorWindow RecordInitializationOpen(EditorWindow window)
    {
        if (_initializing)
        {
            var open = _openWindows.Values.FirstOrDefault(entry => ReferenceEquals(entry.Window, window));
            if (open is not null && !_initializationOpenOrder.Contains(open))
                _initializationOpenOrder.Add(open);
        }
        return window;
    }

    internal EditorWindow? RestorationTarget(string id, string declarationId, Type type)
    {
        if (_openWindows.TryGetValue(id, out var exact) && exact.Window.GetType() == type)
            return exact.Window;
        if (
            _registrations.TryGetValue(declarationId, out var registration)
            && registration.Descriptor.Instances == EditorWindowInstances.Single
        )
            return _openWindows
                .Values.FirstOrDefault(open => open.DeclarationId == declarationId && open.Window.GetType() == type)
                ?.Window;
        return null;
    }

    internal void StageRestored(string id, string declarationId, EditorWindow? window)
    {
        if (window is null || _openWindows.Values.Any(open => ReferenceEquals(open.Window, window)))
            return;
        if (_closedDuringInitialization.Contains(id))
            return;
        if (
            _registrations.TryGetValue(declarationId, out var registration)
            && !registration.WindowType.IsInstanceOfType(window)
        )
            return;
        if (
            registration?.Descriptor.Instances == EditorWindowInstances.Single
            && _closedDuringInitialization.Contains(declarationId)
        )
            return;
        if (_openWindows.ContainsKey(id))
            return;
        Show(id, declarationId, window);
        if (registration is not null)
            NormalizeInitialization(registration);
    }

    // Runtime factories may be registered by CodeInitializing. Reconcile
    // staged instances when their registration becomes available, before Open.
    private void NormalizeInitialization(ManagedWindowRegistration registration)
    {
        if (!_initializing)
            return;
        string id = registration.Descriptor.Id;
        var matching = _openWindows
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
                _openWindows.Remove(instanceId);
                continue;
            }
            retained = true;
            if (registration.Descriptor.Instances == EditorWindowInstances.Single && instanceId != id)
            {
                _openWindows.Remove(instanceId);
                _openWindows[id] = open;
            }
        }
    }

    internal void CompleteInitialization()
    {
        foreach (var registration in _registrations.Values)
            NormalizeInitialization(registration);
        foreach (
            var id in _openWindows
                .Where(entry => !_registrations.ContainsKey(entry.Value.DeclarationId))
                .Select(entry => entry.Key)
                .ToArray()
        )
            _openWindows.Remove(id);
        var opening = _openWindows
            .OrderBy(entry =>
            {
                int index = _initializationOpenOrder.IndexOf(entry.Value);
                return index < 0 ? int.MaxValue : index;
            })
            .ToArray();
        _initializing = false;
        _closedDuringInitialization.Clear();
        _initializationOpenOrder.Clear();
        foreach (var (id, open) in opening)
        {
            if (open.Enabled || !_openWindows.TryGetValue(id, out var current) || !ReferenceEquals(open, current))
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
