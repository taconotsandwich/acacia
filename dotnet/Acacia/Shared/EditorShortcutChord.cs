namespace Acacia.Shared
{
    // Keep the managed declaration checks in sync with ShortcutChord::parse
    // in acacia-script-manifest. The generator and runtime share this check.
    internal static class EditorShortcutChord
    {
        internal static string? Error(string text)
        {
            string[] parts = text.Split('+');
            int modifiers = 0;
            for (int index = 0; index < parts.Length - 1; index++)
            {
                string modifier = parts[index].Trim();
                int flag;
                switch (AsciiLower(modifier))
                {
                    case "ctrl":
                    case "control":
                    case "cmd":
                    case "command":
                        flag = 1;
                        break;
                    case "shift":
                        flag = 2;
                        break;
                    case "alt":
                    case "option":
                        flag = 4;
                        break;
                    case "":
                        return "it has an empty part";
                    default:
                        return $"'{modifier}' is not Ctrl, Shift or Alt";
                }

                if ((modifiers & flag) != 0)
                    return $"it names '{modifier}' twice";
                modifiers |= flag;
            }

            string key = parts[parts.Length - 1].Trim();
            if (key.Length == 0)
                return "it names no key";
            return IsKey(key) ? null : $"'{key}' is not a key a shortcut can name";
        }

        private static string? AsciiLower(string text)
        {
            foreach (char character in text)
            {
                if (character > 127)
                    return null;
            }
            return text.ToLowerInvariant();
        }

        private static bool IsKey(string text)
        {
            string? key = AsciiLower(text);
            if (key is null)
                return false;
            if (key.Length == 1 && ((key[0] >= 'a' && key[0] <= 'z') || (key[0] >= '0' && key[0] <= '9')))
                return true;
            if (key.Length > 1 && key[0] == 'f')
            {
                int number = 0;
                for (int index = 1; index < key.Length; index++)
                {
                    char digit = key[index];
                    if (digit < '0' || digit > '9')
                        return false;
                    number = number * 10 + digit - '0';
                    if (number > 12)
                        return false;
                }
                return number >= 1;
            }
            switch (key)
            {
                case "space":
                case "enter":
                case "return":
                case "escape":
                case "esc":
                case "tab":
                case "backspace":
                case "delete":
                case "del":
                case "insert":
                case "home":
                case "end":
                case "pageup":
                case "pagedown":
                case "up":
                case "arrowup":
                case "down":
                case "arrowdown":
                case "left":
                case "arrowleft":
                case "right":
                case "arrowright":
                case "comma":
                case ",":
                case "period":
                case ".":
                case "slash":
                case "/":
                case "semicolon":
                case ";":
                case "quote":
                case "'":
                case "bracketleft":
                case "[":
                case "bracketright":
                case "]":
                case "backslash":
                case "\\":
                case "minus":
                case "-":
                case "equal":
                case "=":
                case "backquote":
                case "`":
                    return true;
                default:
                    return false;
            }
        }
    }
}
