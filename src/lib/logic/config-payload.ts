import type { AppConfig, WriteConfigArgs } from '../tauri/types';

/** The hotkeys when config.json has none; Rust has the same defaults. */
export const DEFAULT_CHECK_NEAREST_KEY = 'F9';
export const DEFAULT_VIEW_NEAREST_KEY = 'F10';

/** The settings form as the page holds it. */
export interface ConfigForm {
  autoAttachEnabled: boolean;
  startInTray: boolean;
  exitWithGame: boolean;
  launchArgs: string;
  /** '' = 미지정 */
  graphicsPreset: string;
  /** '' = 사용 안 함 */
  checkNearestKey: string;
  /** '' = 사용 안 함 */
  viewNearestKey: string;
  /** The game path to write: the saved one ('apply') or the new one ('savePath'). */
  gamePath: string | null;
}

/**
 * The write_config arguments for the page's two save buttons.
 * - 'apply' (설정 적용 및 서버 재시작): ip, port and useSecureConnection are
 *   cleared to null.
 * - 'savePath' (경로 설정/변경): ip, port and useSecureConnection are kept
 *   from the freshly loaded config.
 * Both write the rest from the live form, saved or not.
 */
export function buildWriteConfigArgs(
  form: ConfigForm,
  stored: AppConfig | null,
  mode: 'apply' | 'savePath',
): WriteConfigArgs {
  if (mode === 'apply') {
    // QUIRK(WUMA-77): drops a hand-set ip/port from config.json.
    return {
      ip: null,
      port: null,
      useSecureConnection: null,
      autoAttachEnabled: form.autoAttachEnabled,
      startInTray: form.startInTray,
      gamePath: form.gamePath,
      launchArgs: form.launchArgs,
      graphicsPreset: form.graphicsPreset || null,
      exitWithGame: form.exitWithGame,
      checkNearestKey: form.checkNearestKey,
      viewNearestKey: form.viewNearestKey,
    };
  }
  // QUIRK(WUMA-77): also writes unsaved form state, not just the path.
  return {
    ip: stored?.ip ?? null,
    port: stored?.port ?? null,
    useSecureConnection: stored?.useSecureConnection ?? null,
    autoAttachEnabled: form.autoAttachEnabled,
    startInTray: form.startInTray,
    gamePath: form.gamePath,
    launchArgs: form.launchArgs,
    graphicsPreset: form.graphicsPreset || null,
    exitWithGame: form.exitWithGame,
    checkNearestKey: form.checkNearestKey,
    viewNearestKey: form.viewNearestKey,
  };
}
