// Dev-only Tauri IPC mock for looking at the UI in a normal browser
// (spec 0015, S34-S40 DOM checks). Loaded only by `bun run dev:mock`
// (WUMA_MOCK_IPC=1); never part of a build.
//
// URL flags pick a state: ?attached, ?room, ?inTray. In the console,
// window.__mock.emit(name, payload) fires a backend event, e.g.
//   __mock.emit('handle-tracker-error', '드라이버를 사용할 수 없습니다. ...')
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { emit } from '@tauri-apps/api/event';

const flags = new URLSearchParams(location.search);

const config = {
  ip: null,
  port: null,
  useSecureConnection: null,
  autoAttachEnabled: false,
  startInTray: flags.has('inTray'),
  gamePath: 'C:\\Games\\Wuthering Waves\\Client-Win64-Shipping.exe',
  launchArgs: '-dx12',
  graphicsPreset: 'hd',
  exitWithGame: false,
  checkNearestKey: null,
  viewNearestKey: null,
};

const globalState = {
  procState: flags.has('attached') ? 1 : 0,
  serverState: 1,
  connectionUrl: '127.0.0.1:46821',
  externalConnectionCode: flags.has('room') ? 'ABCD1234' : null,
  activeOffsetName: flags.has('attached') ? 'driver' : null,
};

const doctorReport = {
  ok: false,
  verdict: '드라이버를 시작하지 못했습니다 (오류 2).',
  steps: [
    { name: '드라이버 파일', ok: true, detail: '있음 (43016 bytes)' },
    { name: '서비스 시작', ok: false, detail: '시작 실패 (오류 2)' },
  ],
  fixed: [],
  reportText: '[명조 맵스 트래커 드라이버 진단]\n(mock)',
};

export const calls = [];

mockWindows('main');
mockIPC(
  (cmd, args) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'is_store_build':
        return false;
      case 'channel_get_config':
        return config;
      case 'channel_get_global_state':
        return globalState;
      case 'plugin:app|version':
        return '2.3.0';
      case 'plugin:updater|check':
        return null;
      case 'scan_game_candidates':
        return [config.gamePath];
      case 'run_driver_doctor':
        return doctorReport;
      case 'find_and_attach':
        throw '게임이 실행 중이 아닙니다.';
      default:
        return null;
    }
  },
  { shouldMockEvents: true },
);

window.__mock = { emit, calls, config, globalState };
