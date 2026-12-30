import { describe, expect, test } from 'bun:test';
import keys from '../src/lib/logic/hotkey-keys.json';
import {
  hotkeyFrom,
  hotkeySlotWarning,
  isMacUnsupportedHotkey,
  shouldCancelHotkeyRecording,
  type KeyPress,
} from '../src/lib/logic/hotkey';

const press = (
  code: string,
  extra: Partial<KeyPress> = {},
  options?: { macOS?: boolean },
) =>
  hotkeyFrom(
    {
      code,
      key: '',
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      ...extra,
    },
    options,
  );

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

  test('Cmd (Meta) combinations are rejected instead of stripping Meta', () => {
    expect(press('F9', { metaKey: true })).toBeNull();
    expect(press('KeyQ', { metaKey: true })).toBeNull();
    expect(press('F9', { metaKey: true, ctrlKey: true })).toBeNull();
  });

  test('F21-F24 are accepted on Windows and rejected on macOS', () => {
    for (const key of ['F21', 'F22', 'F23', 'F24']) {
      expect(press(key)).toBe(key);
      expect(press(key, {}, { macOS: true })).toBeNull();
      expect(isMacUnsupportedHotkey(key)).toBe(true);
      expect(isMacUnsupportedHotkey(`Ctrl+${key}`)).toBe(true);
    }
    expect(press('F20', {}, { macOS: true })).toBe('F20');
    expect(isMacUnsupportedHotkey('F20')).toBe(false);
    expect(isMacUnsupportedHotkey('')).toBe(false);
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

describe('shouldCancelHotkeyRecording', () => {
  test('cancels only when recording and pointerdown lands outside button', () => {
    expect(shouldCancelHotkeyRecording(true, false)).toBe(true);
    expect(shouldCancelHotkeyRecording(true, true)).toBe(false);
    expect(shouldCancelHotkeyRecording(false, false)).toBe(false);
    expect(shouldCancelHotkeyRecording(false, true)).toBe(false);
  });
});

describe('hotkeySlotWarning', () => {
  const err = {
    key: 'Alt+Q',
    message: '등록 실패 안내',
  };

  test('shows macOS registration error only when matching key is active on macOS', () => {
    expect(
      hotkeySlotWarning({
        value: 'Alt+Q',
        macOS: true,
        registrationError: err,
      }),
    ).toBe('등록 실패 안내');

    // Changing to another key or disabling clears the warning immediately.
    expect(
      hotkeySlotWarning({
        value: 'F9',
        macOS: true,
        registrationError: err,
      }),
    ).toBe('');
    expect(
      hotkeySlotWarning({
        value: '',
        macOS: true,
        registrationError: err,
      }),
    ).toBe('');

    // Windows never shows macOS registration errors.
    expect(
      hotkeySlotWarning({
        value: 'Alt+Q',
        macOS: false,
        registrationError: err,
      }),
    ).toBe('');
  });

  test('prioritizes unsupported keys and duplicates ahead of registration errors', () => {
    expect(
      hotkeySlotWarning({
        value: 'F21',
        macOS: true,
        duplicateOfCheck: true,
        registrationError: { key: 'F21', message: 'backend' },
      }),
    ).toContain('F21~F24');

    expect(
      hotkeySlotWarning({
        value: 'Alt+Q',
        macOS: true,
        duplicateOfCheck: true,
        registrationError: err,
      }),
    ).toContain('체크 단축키와 같아서');
  });
});
