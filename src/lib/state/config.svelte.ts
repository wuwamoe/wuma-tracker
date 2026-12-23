// The settings form and the two ways it is saved.
import toast from 'svelte-5-french-toast';
import * as api from '$lib/tauri/api';
import {
  buildWriteConfigArgs,
  DEFAULT_CHECK_NEAREST_KEY,
  DEFAULT_VIEW_NEAREST_KEY,
} from '$lib/logic/config-payload';
import { errorText } from '$lib/logic/format';

class ConfigState {
  autoAttachEnabled = $state(false);
  startInTray = $state(false);
  /** 연결된 게임이 종료되면 트래커도 종료 */
  exitWithGame = $state(false);
  savedGamePath = $state<string | null>(null);
  /** 게임 실행 시 전달할 추가 명령 인자 */
  launchArgs = $state('');
  /** -krqlv 그래픽 프리셋 ('' = 미지정) */
  graphicsPreset = $state('');
  /** 가장 가까운 핀을 체크하는 키 ('' = 사용 안 함) */
  checkNearestKey = $state(DEFAULT_CHECK_NEAREST_KEY);
  /** 가장 가까운 핀의 설명을 여닫는 키 ('' = 사용 안 함) */
  viewNearestKey = $state(DEFAULT_VIEW_NEAREST_KEY);
}

export const config = new ConfigState();

function form(gamePath: string | null) {
  return {
    autoAttachEnabled: config.autoAttachEnabled,
    startInTray: config.startInTray,
    exitWithGame: config.exitWithGame,
    launchArgs: config.launchArgs,
    graphicsPreset: config.graphicsPreset,
    checkNearestKey: config.checkNearestKey,
    viewNearestKey: config.viewNearestKey,
    gamePath,
  };
}

/** Fills the form from config.json; a missing file shows a toast (WUMA-68). */
export function loadConfig() {
  api
    .getConfig()
    .then((stored) => {
      config.autoAttachEnabled = stored.autoAttachEnabled ?? false;
      config.startInTray = stored.startInTray ?? false;
      config.exitWithGame = stored.exitWithGame ?? false;
      config.savedGamePath = stored.gamePath ?? null;
      config.launchArgs = stored.launchArgs ?? '';
      config.graphicsPreset = stored.graphicsPreset ?? '';
      config.checkNearestKey =
        stored.checkNearestKey ?? DEFAULT_CHECK_NEAREST_KEY;
      config.viewNearestKey = stored.viewNearestKey ?? DEFAULT_VIEW_NEAREST_KEY;
    })
    .catch((err) => {
      console.error('Failed to load config:', err);
      toast.error('설정 불러오기 실패');
    });
}

/** 경로 설정/변경: writes the new path (and the rest of the live form). */
export async function saveGamePath(path: string) {
  try {
    const stored = await api.getConfig();
    await api.writeConfig(buildWriteConfigArgs(form(path), stored, 'savePath'));
    config.savedGamePath = path;
    toast.success('게임 경로가 저장되었습니다.');
  } catch (err) {
    toast.error(`경로 저장 실패: ${err}`);
  }
}

/** 설정 적용 및 서버 재시작 */
export function applyAndRestart() {
  const handler = async () => {
    await api.writeConfig(
      buildWriteConfigArgs(form(config.savedGamePath), null, 'apply'),
    );
    await api.restartServer();
  };

  toast.promise(handler(), {
    loading: '설정 저장 및 서버 재시작 중...',
    success: '설정이 적용되었고 서버가 재시작되었습니다.',
    error: (err) => {
      console.error('Apply and restart failed:', err);
      return `작업 실패: ${errorText(err)}`;
    },
  });
}
