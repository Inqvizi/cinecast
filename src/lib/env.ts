export interface TauriWindow extends Window {
  __TAURI_INTERNALS__?: unknown;
}

export function isTauriHost(): boolean {
  if (typeof window === 'undefined') {
    return false;
  }
  return '__TAURI_INTERNALS__' in (window as TauriWindow);
}

const DEFAULT_SERVER_PORT = 38420;

export interface ParsedRemoteRoom {
  baseUrl: string;
  key?: string;
}

/**
 * Parses a pasted invite link or host URL (e.g., https://abc.trycloudflare.com/?key=xyz
 * or http://192.168.1.10:38420).
 */
export function parseRemoteRoomUrl(rawInput: string): ParsedRemoteRoom | null {
  const trimmed = rawInput.trim();
  if (!trimmed) return null;

  const withScheme = /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
  try {
    const parsed = new URL(withScheme);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return null;
    }
    const baseUrl = `${parsed.protocol}//${parsed.host}`;
    const key = parsed.searchParams.get('key')?.trim() || undefined;
    return { baseUrl, key };
  } catch {
    return null;
  }
}

export function getApiBaseUrl(
  serverPort: number = DEFAULT_SERVER_PORT,
  remoteBaseUrl?: string | null
): string {
  if (remoteBaseUrl) {
    return remoteBaseUrl.replace(/\/+$/, '');
  }
  if (isTauriHost()) {
    return `http://127.0.0.1:${serverPort}`;
  }
  return '';
}

export function getWsUrl(
  serverPort: number = DEFAULT_SERVER_PORT,
  remoteBaseUrl?: string | null
): string {
  if (remoteBaseUrl) {
    const clean = remoteBaseUrl.replace(/\/+$/, '');
    const wsBase = clean.replace(/^http/i, 'ws');
    return `${wsBase}/ws`;
  }
  if (isTauriHost()) {
    return `ws://127.0.0.1:${serverPort}/ws`;
  }
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${protocol}//${window.location.host}/ws`;
}
