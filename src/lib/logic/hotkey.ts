import keys from './hotkey-keys.json';

/** What a hotkey is read from; a KeyboardEvent fits. */
export type KeyPress = Pick<
  KeyboardEvent,
  'code' | 'key' | 'ctrlKey' | 'altKey' | 'shiftKey'
> & { metaKey?: boolean };

// hotkey-keys.json is shared with Rust: platform/windows/hotkey.rs parses it at
// runtime for Windows virtual-key codes, and platform/macos/hotkey.rs validates
// its kVK_* mapping against every entry in unit tests.
// By `code`, because with a Korean IME on `key` is 'Process' or a Hangul letter.
const nameByCode = new Map(keys.map(({ code, name }) => [code, name]));

/** Carbon HIToolbox/Events.h defines kVK_F1..kVK_F20 only. */
const MACOS_UNSUPPORTED_KEYS = new Set(['F21', 'F22', 'F23', 'F24']);

/** True when a stored hotkey string uses a base key unsupported on macOS. */
export function isMacUnsupportedHotkey(hotkey: string): boolean {
  if (!hotkey) return false;
  const base = hotkey.split('+').at(-1) ?? '';
  return MACOS_UNSUPPORTED_KEYS.has(base);
}

/** The modifiers held, as the start of a hotkey: 'Ctrl+Shift+' or ''. */
export const heldModifiers = (e: KeyPress): string =>
  (e.ctrlKey ? 'Ctrl+' : '') +
  (e.altKey ? 'Alt+' : '') +
  (e.shiftKey ? 'Shift+' : '');

/**
 * The hotkey as config.json has it, e.g. 'F9' or 'Ctrl+Shift+Q'. Null for a
 * modifier alone, Meta/Cmd combinations, or a key that can't be one.
 */
export function hotkeyFrom(
  e: KeyPress,
  options?: { macOS?: boolean },
): string | null {
  if (e.metaKey) return null;
  let code = e.code;
  if (/^Numpad(\d|Decimal)$/.test(code)) {
    // NumLock off, or Shift held: Windows reports the key's other meaning.
    if (e.key === 'Clear') return null;
    if (nameByCode.has(e.key)) code = e.key;
  }
  if (code === 'NumpadEnter') code = 'Enter';
  const name = nameByCode.get(code);
  if (name === undefined) return null;
  if (options?.macOS && MACOS_UNSUPPORTED_KEYS.has(name)) return null;
  return heldModifiers(e) + name;
}

/**
 * Whether a window pointerdown event should cancel an active hotkey recording.
 * Clicking anywhere outside the trigger button cancels recording, even on
 * macOS WebKit where clicking non-focusable elements or another button does
 * not automatically move focus or fire `blur`.
 */
export function shouldCancelHotkeyRecording(
  recording: boolean,
  buttonContainsTarget: boolean,
): boolean {
  return recording && !buttonContainsTarget;
}

/**
 * Returns the warning text for a hotkey slot, or '' when valid.
 * Backend registration errors only apply on macOS while the current value
 * still matches the key that failed to register.
 */
export function hotkeySlotWarning(options: {
  value: string;
  macOS: boolean;
  duplicateOfCheck?: boolean;
  registrationError?: { key: string; message: string } | null;
}): string {
  const { value, macOS, duplicateOfCheck, registrationError } = options;
  if (macOS && isMacUnsupportedHotkey(value)) {
    return 'F21~F24 키는 macOS에서 지원되지 않습니다. 다른 키로 변경하세요.';
  }
  if (duplicateOfCheck && value !== '') {
    return '체크 단축키와 같아서 동작하지 않습니다. 다른 키로 바꾸세요.';
  }
  if (
    macOS &&
    value !== '' &&
    registrationError &&
    registrationError.key === value
  ) {
    return registrationError.message;
  }
  return '';
}
