import { describe, expect, test } from 'bun:test';
import {
  errorText,
  formatRoomCode,
  isExpectedGameExe,
} from '../src/lib/logic/format';

describe('formatRoomCode', () => {
  test('splits after four characters', () => {
    expect(formatRoomCode('ABCD1234')).toBe('ABCD-1234');
  });
  test('empty without a code', () => {
    expect(formatRoomCode(undefined)).toBe('');
    expect(formatRoomCode('')).toBe('');
  });
});

describe('isExpectedGameExe', () => {
  test('matches the file name on either separator', () => {
    expect(isExpectedGameExe('C:\\a b\\Client-Win64-Shipping.exe')).toBe(true);
    expect(isExpectedGameExe('/x/Client-Win64-Shipping.exe')).toBe(true);
  });
  test('rejects anything else, case included', () => {
    expect(isExpectedGameExe('C:\\a\\client-win64-shipping.exe')).toBe(false);
    expect(isExpectedGameExe('C:\\a\\Launcher.exe')).toBe(false);
  });
});

describe('errorText', () => {
  test('uses the message of an Error, String() otherwise', () => {
    expect(errorText(new Error('boom'))).toBe('boom');
    expect(errorText('게임이 실행 중이 아닙니다.')).toBe(
      '게임이 실행 중이 아닙니다.',
    );
  });
});
