// Backend-driven state the page shows: global state, position, version,
// and the tracker-error banner. initTracker() wires it to the backend.
import toast from 'svelte-5-french-toast';
import { getVersion } from '@tauri-apps/api/app';
import * as api from '$lib/tauri/api';
import type {
  GlobalState,
  HotkeyRegistrationStatus,
  PlayerInfo,
} from '$lib/tauri/types';
import { checkUpdates } from '$lib/updater';
import { loadConfig } from './config.svelte';

class Tracker {
  globalState = $state<GlobalState>({
    procState: 0,
    serverState: 0,
  });
  location = $state<PlayerInfo>();
  appVersion = $state('');
  hotkeyStatus = $state<HotkeyRegistrationStatus>({
    checkNearestError: null,
    viewNearestError: null,
  });
}

export const tracker = new Tracker();

/** The 트래커 오류 banner: shown until cleared or for 60 s after the last error. */
class ErrorBanner {
  message = $state('');
  /** When the last error arrived; the page's timer effect counts from it. */
  lastUpdated = $state<number | null>(null);
  /** Seconds since lastUpdated. clear() leaves it as it is. */
  elapsed = $state(0);

  get show() {
    return this.message !== '' && this.elapsed < 60;
  }

  // Depends on the Rust NativeError::DriverUnavailable message being the only
  // tracker error that contains this word (pinned by a Rust test).
  get isDriverError() {
    return this.message.includes('드라이버');
  }

  set(message: string) {
    this.message = message;
    this.lastUpdated = Date.now();
    this.elapsed = 0;
  }

  clear() {
    this.message = '';
    this.lastUpdated = null;
  }
}

export const errorBanner = new ErrorBanner();

/**
 * Startup: update check, config, state snapshot, version, then the four
 * event subscriptions, in that order. Returns the cleanup.
 */
export function initTracker() {
  // Register hotkey status listener before loadConfig() so macOS startup
  // replay from channel_get_config is never missed.
  const unlistenHotkeyStatus = api.onHotkeyStatus((status) => {
    tracker.hotkeyStatus = status;
  });

  // 업데이트 확인
  checkUpdates();

  // 저장된 설정 불러오기
  loadConfig();

  // 전역 상태 동기화
  // QUIRK(WUMA-78): the snapshot is read before the listeners below exist,
  // so a change in between is lost.
  api
    .getGlobalState()
    .then((state) => {
      tracker.globalState = state;
    })
    .catch((err) => {
      console.error('전역 상태 동기화 실패:', err);
    });

  // 앱 버전 가져오기
  getVersion()
    .then((x) => (tracker.appVersion = x))
    .catch((err) => {
      console.error('Failed to get app version:', err);
    });

  // --- 이벤트 리스너 설정 ---
  // 플레이어 위치 변경 리스너
  const unlistenLocation = api.onLocationChange((info) => {
    tracker.location = info;
  });
  // 트래커 오류 리스너
  const unlistenError = api.onTrackerError((message) => {
    errorBanner.set(message);
  });
  const unlistenToastError = api.onErrorToast((message) => {
    console.error(message);
    toast.error(message, {
      duration: 3000,
      position: 'top-center',
    });
  });
  const unlistenServerState = api.onGlobalStateChange((state) => {
    console.log(state);
    tracker.globalState = state;
  });

  // 컴포넌트 언마운트 시 리스너 해제
  return () => {
    unlistenLocation.then((f) => f());
    unlistenError.then((f) => f());
    unlistenServerState.then((f) => f());
    unlistenToastError.then((f) => f());
    unlistenHotkeyStatus.then((f) => f());
  };
}
