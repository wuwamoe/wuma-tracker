// 게임 경로 선택: the picker dialog and launching the game.
import toast from 'svelte-5-french-toast';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import * as api from '$lib/tauri/api';
import { GAME_EXE_NAME } from '$lib/platform';
import { errorText, isExpectedGameExe } from '$lib/logic/format';
import { config, saveGamePath } from './config.svelte';
import { errorBanner } from './tracker.svelte';

type PickerMode = 'launch' | 'save';

class GamePathState {
  open = $state(false);
  candidates = $state<string[]>([]);
  selected = $state('');
  mode = $state<PickerMode>('launch');
  scanning = $state(false);
}

export const gamePath = new GamePathState();

export async function openGamePathPicker(mode: PickerMode) {
  gamePath.scanning = true;
  try {
    const candidates = await api.scanGameCandidates();
    gamePath.candidates = candidates;
    gamePath.selected = candidates[0] ?? '';
    gamePath.mode = mode;
    if (candidates.length === 0) {
      await pickCustomPath(mode);
    } else {
      gamePath.open = true;
    }
  } catch (err) {
    toast.error(`경로 탐색 실패: ${err}`);
  } finally {
    gamePath.scanning = false;
  }
}

export async function pickCustomPath(mode: PickerMode) {
  const selected = await openFileDialog({
    title: `게임 실행 파일 선택 (${GAME_EXE_NAME})`,
    filters: [{ name: GAME_EXE_NAME, extensions: ['exe'] }],
  });
  if (!selected) return;
  const path = Array.isArray(selected) ? selected[0] : selected;
  // QUIRK(WUMA-82): accepts only the Windows executable, on macOS too.
  if (!isExpectedGameExe(path)) {
    toast.error(`${GAME_EXE_NAME} 파일을 선택해주세요.`);
    return;
  }
  gamePath.open = false;
  if (mode === 'launch') {
    doLaunch(path);
  } else {
    await saveGamePath(path);
  }
}

export async function confirmPickerSelection() {
  gamePath.open = false;
  if (gamePath.mode === 'launch') {
    doLaunch(gamePath.selected);
  } else {
    await saveGamePath(gamePath.selected);
  }
}

export function doLaunch(path: string) {
  const promise = api.launchAndAttach(path);
  promise
    .then(() => {
      config.savedGamePath = path;
      errorBanner.clear();
    })
    .catch(() => {});
  toast.promise(promise, {
    loading: '게임 실행 중... (최대 60초 소요)',
    success: '게임 실행됨!',
    error: (err) => `게임 실행 실패: ${errorText(err)}`,
  });
}
