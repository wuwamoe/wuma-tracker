import keys from './hotkey-keys.json';

/** What a hotkey is read from; a KeyboardEvent fits. */
export type KeyPress = Pick<
  KeyboardEvent,
  'code' | 'key' | 'ctrlKey' | 'altKey' | 'shiftKey'
>;

// hotkey-keys.json is shared with Rust (platform/windows/hotkey.rs): the name
// saved in config.json, the browser's code and the Windows virtual-key code.
// By `code`, because with a Korean IME on `key` is 'Process' or a Hangul letter.
const nameByCode = new Map(keys.map(({ code, name }) => [code, name]));

/** The modifiers held, as the start of a hotkey: 'Ctrl+Shift+' or ''. */
export const heldModifiers = (e: KeyPress): string =>
  (e.ctrlKey ? 'Ctrl+' : '') +
  (e.altKey ? 'Alt+' : '') +
  (e.shiftKey ? 'Shift+' : '');

/**
 * The hotkey as config.json has it, e.g. 'F9' or 'Ctrl+Shift+Q'. Null for a
 * modifier alone, or a key that can't be one.
 */
export function hotkeyFrom(e: KeyPress): string | null {
  let code = e.code;
  if (/^Numpad(\d|Decimal)$/.test(code)) {
    // NumLock off, or Shift held: Windows reports the key's other meaning.
    if (e.key === 'Clear') return null;
    if (nameByCode.has(e.key)) code = e.key;
  }
  if (code === 'NumpadEnter') code = 'Enter';
  const name = nameByCode.get(code);
  return name === undefined ? null : heldModifiers(e) + name;
}
