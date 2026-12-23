import { describe, expect, test } from 'bun:test';
import { buildWriteConfigArgs } from '../src/lib/logic/config-payload';

const form = {
  autoAttachEnabled: true,
  startInTray: false,
  exitWithGame: true,
  launchArgs: '-dx12',
  graphicsPreset: 'hd',
  checkNearestKey: 'F8',
  viewNearestKey: 'F7',
  gamePath: 'C:\\Games\\Client-Win64-Shipping.exe',
};
const stored = {
  ip: '0.0.0.0',
  port: 50000,
  useSecureConnection: false,
  autoAttachEnabled: false,
};

describe('buildWriteConfigArgs', () => {
  test("'apply' clears ip, port and useSecureConnection (WUMA-77)", () => {
    expect(buildWriteConfigArgs(form, stored, 'apply')).toEqual({
      ip: null,
      port: null,
      useSecureConnection: null,
      autoAttachEnabled: true,
      startInTray: false,
      gamePath: 'C:\\Games\\Client-Win64-Shipping.exe',
      launchArgs: '-dx12',
      graphicsPreset: 'hd',
      exitWithGame: true,
      checkNearestKey: 'F8',
      viewNearestKey: 'F7',
    });
  });

  test("'savePath' keeps stored ip, port and useSecureConnection", () => {
    expect(buildWriteConfigArgs(form, stored, 'savePath')).toEqual({
      ip: '0.0.0.0',
      port: 50000,
      useSecureConnection: false,
      autoAttachEnabled: true,
      startInTray: false,
      gamePath: 'C:\\Games\\Client-Win64-Shipping.exe',
      launchArgs: '-dx12',
      graphicsPreset: 'hd',
      exitWithGame: true,
      checkNearestKey: 'F8',
      viewNearestKey: 'F7',
    });
  });

  test("'savePath' with nothing stored writes nulls", () => {
    const args = buildWriteConfigArgs(form, {}, 'savePath');
    expect([args.ip, args.port, args.useSecureConnection]).toEqual([
      null,
      null,
      null,
    ]);
  });

  test('a hotkey switched off is written as an empty string, not null', () => {
    const args = buildWriteConfigArgs(
      { ...form, checkNearestKey: '', viewNearestKey: '' },
      null,
      'apply',
    );
    expect(args.checkNearestKey).toBe('');
    expect(args.viewNearestKey).toBe('');
  });

  test('an unset graphics preset is written as null', () => {
    const args = buildWriteConfigArgs(
      { ...form, graphicsPreset: '', gamePath: null },
      null,
      'apply',
    );
    expect(args.graphicsPreset).toBeNull();
    expect(args.gamePath).toBeNull();
  });
});
