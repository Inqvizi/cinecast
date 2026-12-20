import { useEffect } from 'react';

interface ShortcutHandlers {
  enabled: boolean;
  onPlayPause: () => void;
  onSeekRelative: (deltaSec: number) => void;
  onVolumeDelta: (delta: number) => void;
  onToggleMute: () => void;
  onToggleFullscreen: () => void;
  onToggleHud: () => void;
}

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

      switch (e.code) {
        case 'Space':
          e.preventDefault();
          handlers.onPlayPause();
          break;
        case 'ArrowLeft':
          e.preventDefault();
          handlers.onSeekRelative(-5);
          break;
        case 'ArrowRight':
          e.preventDefault();
          handlers.onSeekRelative(5);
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
