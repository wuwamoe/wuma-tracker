import { GAME_EXE_NAME } from '../platform';

/** `ABCD1234` -> `ABCD-1234`; empty when there is no code. */
export function formatRoomCode(code: string | null | undefined): string {
  return code ? `${code.substring(0, 4)}-${code.substring(4)}` : '';
}

/** Whether a picked file is the game executable (by file name only). */
export function isExpectedGameExe(path: string): boolean {
  const filename = path.split(/[\\/]/).pop() ?? '';
  return filename === GAME_EXE_NAME;
}

/** The message shown for a rejected command. */
export function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
