import { describe, expect, test } from 'bun:test';
import keys from '../src/lib/logic/hotkey-keys.json';
import { hotkeyFrom, type KeyPress } from '../src/lib/logic/hotkey';

const press = (code: string, extra: Partial<KeyPress> = {}) =>
  hotkeyFrom({
    code,
    key: '',
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...extra,
  });

describe('hotkeyFrom', () => {
  test('a key alone, and with modifiers in a fixed order', () => {
    expect(press('F9')).toBe('F9');
    expect(press('KeyQ', { shiftKey: true, altKey: true, ctrlKey: true })).toBe(
      'Ctrl+Alt+Shift+Q',
    );
    expect(press('NumpadAdd', { ctrlKey: true })).toBe('Ctrl+Num+');
  });

  test('the Korean IME does not matter', () => {
    expect(press('KeyQ', { key: 'Process' })).toBe('Q');
    expect(press('KeyQ', { key: 'ㅂ' })).toBe('Q');
  });

  test('modifiers alone and unknown keys are no hotkey', () => {
    expect(press('ControlLeft', { ctrlKey: true })).toBeNull();
    expect(press('AltRight', { altKey: true })).toBeNull();
    expect(press('MetaLeft')).toBeNull();
    expect(press('')).toBeNull();
  });

  test('the number pad follows NumLock', () => {
    expect(press('Numpad4', { key: '4' })).toBe('Num4');
    expect(press('Numpad4', { key: 'ArrowLeft' })).toBe('Left');
    expect(press('NumpadDecimal', { key: 'Delete' })).toBe('Delete');
    expect(press('Numpad5', { key: 'Clear' })).toBeNull();
    expect(press('NumpadEnter', { key: 'Enter' })).toBe('Enter');
  });
});

test('no key is listed twice', () => {
  for (const field of ['name', 'code', 'vk'] as const) {
    expect(new Set(keys.map((k) => k[field])).size).toBe(keys.length);
  }
});
