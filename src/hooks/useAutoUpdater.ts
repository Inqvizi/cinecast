import { useCallback, useEffect, useState } from 'react';
import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { isTauriHost } from '../lib/env';

export interface AutoUpdaterState {
  availableVersion: string | null;
  installing: boolean;
  installUpdate: () => Promise<void>;
}

/**
 * Checks for signed Tauri v2 updates from GitHub Releases (`latest.json`) silently
 * on desktop startup. Fails quietly if the updater endpoint or signing key is not
 * yet configured so playback is never interrupted.
 */
export function useAutoUpdater(): AutoUpdaterState {
  const [update, setUpdate] = useState<Update | null>(null);
  const [installing, setInstalling] = useState(false);

  useEffect(() => {
    if (!isTauriHost()) return;
    let active = true;

    void check()
      .then((result) => {
        if (active && result) {
          setUpdate(result);
        }
      })
      .catch(() => {
        // Silently ignore when offline or before signing key/endpoint are configured.
      });

    return () => {
      active = false;
    };
  }, []);

  const installUpdate = useCallback(async () => {
    if (!update || installing) return;
    setInstalling(true);
    try {
      await update.downloadAndInstall();
      await relaunch();
    } catch {
      setInstalling(false);
    }
  }, [update, installing]);

  return {
    availableVersion: update?.version ?? null,
    installing,
    installUpdate,
  };
}
