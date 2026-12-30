// Shapes that cross the Tauri IPC boundary. They mirror the Rust types
// pinned in src-tauri/src/contract_tests.rs; keep both sides in step.

/** config.json, as channel_get_config returns it. */
export interface AppConfig {
  ip?: string;
  port?: number;
  useSecureConnection?: boolean;
  autoAttachEnabled?: boolean;
  startInTray?: boolean;
  gamePath?: string;
  launchArgs?: string;
  graphicsPreset?: string;
  exitWithGame?: boolean;
  checkNearestKey?: string;
  viewNearestKey?: string;
}

/** The eleven write_config arguments; null clears a key. */
export interface WriteConfigArgs {
  ip: string | null;
  port: number | null;
  useSecureConnection: boolean | null;
  autoAttachEnabled: boolean;
  startInTray: boolean;
  gamePath: string | null;
  launchArgs: string;
  graphicsPreset: string | null;
  exitWithGame: boolean;
  /** e.g. `Ctrl+Shift+Q`; '' is off, and an absent one means F9. */
  checkNearestKey: string;
  /** The same, but an absent one means F10. */
  viewNearestKey: string;
}

export interface GlobalState {
  procState: number;
  serverState: number;
  connectionUrl?: string;
  externalConnectionCode?: string;
  activeOffsetName?: string;
}

export interface PlayerInfo {
  x: number;
  y: number;
  z: number;
  pitch: number;
  yaw: number;
  roll: number;
  /** Loaded world's short name (e.g. `AkiWorld_WP`); absent when unknown. */
  world?: string;
}

/** run_driver_doctor's result (spec 0014). Windows only. */
export interface DoctorStep {
  name: string;
  ok: boolean;
  detail: string;
}

export interface DoctorReport {
  ok: boolean;
  verdict: string;
  steps: DoctorStep[];
  fixed: string[];
  reportText: string;
}

/** macOS global hotkey registration failure for a single slot. */
export interface HotkeySlotError {
  key: string;
  status: number;
  message: string;
}

/** Latest macOS global hotkey registration status from the backend. */
export interface HotkeyRegistrationStatus {
  checkNearestError: HotkeySlotError | null;
  viewNearestError: HotkeySlotError | null;
}

// GlobalState.procState / serverState values.
export const PROC_DETACHED = 0;
export const PROC_ATTACHED = 1;
export const SERVER_DOWN = 0;
export const SERVER_LISTENING = 1;
