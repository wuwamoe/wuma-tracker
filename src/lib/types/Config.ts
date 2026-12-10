export default interface AppConfig {
  ip?: string;
  port?: number;
  useSecureConnection?: boolean;
  autoAttachEnabled?: boolean;
  startInTray?: boolean;
  gamePath?: string;
  launchArgs?: string;
  graphicsPreset?: string;
  exitWithGame?: boolean;
}
