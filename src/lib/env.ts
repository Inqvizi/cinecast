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

export function getApiBaseUrl(serverPort: number = DEFAULT_SERVER_PORT): string {
  if (isTauriHost()) {
    return `http://127.0.0.1:${serverPort}`;
  }
  return '';
}

export function getWsUrl(serverPort: number = DEFAULT_SERVER_PORT): string {
  if (isTauriHost()) {
    return `ws://127.0.0.1:${serverPort}/ws`;
  }
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${protocol}//${window.location.host}/ws`;
}
