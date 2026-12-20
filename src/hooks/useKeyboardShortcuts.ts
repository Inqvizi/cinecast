import { useEffect } from 'react';

interface ShortcutHandlers {
  enabled: boolean;
  onPlayPause: () => void;
  onSeekRelative: (deltaSec: number) => void;
  onVolumeDelta: (delta: number) => void;
  onToggleMute: () => void;
  onToggleFullscreen: () => void;
  onToggleHud: () => void;
  onGoToTime?: () => void;
}

/**
 * VLC-inspired keyboard shortcuts:
 * - Space / K: Play / Pause
 * - Left / Right: ±5s (Shift: ±30s, Ctrl: ±60s)
 * - J / L: ±10s
 * - Up / Down: Local volume ±5%
 * - M: Mute, F: Fullscreen, H: HUD
 */
export function useKeyboardShortcuts(handlers: ShortcutHandlers): void {
  useEffect(() => {
    if (!handlers.enabled) return;

    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)
      ) {
        return;
      }

      const step = e.ctrlKey || e.metaKey ? 60 : e.shiftKey ? 30 : 5;

      if ((e.ctrlKey || e.metaKey) && e.code === 'KeyG' && handlers.onGoToTime) {
        e.preventDefault();
        handlers.onGoToTime();
        return;
      }

      switch (e.code) {
        case 'Space':
        case 'KeyK':
          e.preventDefault();
          handlers.onPlayPause();
          break;
        case 'ArrowLeft':
          e.preventDefault();
          handlers.onSeekRelative(-step);
          break;
        case 'ArrowRight':
          e.preventDefault();
          handlers.onSeekRelative(step);
          break;
        case 'KeyJ':
          e.preventDefault();
          handlers.onSeekRelative(-10);
          break;
        case 'KeyL':
          e.preventDefault();
          handlers.onSeekRelative(10);
          break;
        case 'ArrowUp':
          e.preventDefault();
          handlers.onVolumeDelta(0.05);
          break;
        case 'ArrowDown':
          e.preventDefault();
          handlers.onVolumeDelta(-0.05);
          break;
        case 'KeyM':
          handlers.onToggleMute();
          break;
        case 'KeyF':
          handlers.onToggleFullscreen();
          break;
        case 'KeyH':
          handlers.onToggleHud();
          break;
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handlers]);
}
