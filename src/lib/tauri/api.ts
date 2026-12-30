// The only module that calls invoke() or listen(). Command and event names
// and argument keys are contracts with src-tauri (scripts/contracts.json).
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AppConfig,
  DoctorReport,
  GlobalState,
  HotkeyRegistrationStatus,
  PlayerInfo,
  WriteConfigArgs,
} from './types';

export const isStoreBuild = () => invoke('is_store_build');
export const getConfig = () => invoke<AppConfig>('channel_get_config');
export const getGlobalState = () =>
  invoke<GlobalState>('channel_get_global_state');
export const findAndAttach = () => invoke('find_and_attach');
export const launchAndAttach = (path: string) =>
  invoke('launch_and_attach', { path });
export const scanGameCandidates = () =>
  invoke<string[]>('scan_game_candidates');
export const writeConfig = (args: WriteConfigArgs) =>
  invoke('write_config', { ...args });
export const restartServer = () => invoke('restart_server');
export const restartExternal = () =>
  invoke<string>('restart_external_signaling_client');
export const runDriverDoctor = () => invoke<DoctorReport>('run_driver_doctor');

export const onLocationChange = (
  cb: (info: PlayerInfo) => void,
): Promise<UnlistenFn> =>
  listen<PlayerInfo>('handle-location-change', (e) => cb(e.payload));
export const onTrackerError = (
  cb: (message: string) => void,
): Promise<UnlistenFn> =>
  listen<string>('handle-tracker-error', (e) => cb(e.payload));
export const onErrorToast = (
  cb: (message: string) => void,
): Promise<UnlistenFn> =>
  listen<string>('report-error-toast', (e) => cb(e.payload));
export const onGlobalStateChange = (
  cb: (state: GlobalState) => void,
): Promise<UnlistenFn> =>
  listen<GlobalState>('handle-global-state-change', (e) => cb(e.payload));
export const onHotkeyStatus = (
  cb: (status: HotkeyRegistrationStatus) => void,
): Promise<UnlistenFn> =>
  listen<HotkeyRegistrationStatus>('handle-hotkey-status', (e) =>
    cb(e.payload),
  );
