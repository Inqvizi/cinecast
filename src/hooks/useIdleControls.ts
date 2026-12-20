import { useEffect, useRef, useState } from 'react';

const IDLE_TIMEOUT_MS = 2500;

export function useIdleControls(activePlayback: boolean, pinnedOpen: boolean): boolean {
  const [visible, setVisible] = useState(true);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    const clear = () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };

    if (!activePlayback || pinnedOpen) {
      clear();
      setVisible(true);
      return;
    }

    const scheduleHide = () => {
      clear();
      setVisible(true);
      timerRef.current = window.setTimeout(() => {
        setVisible(false);
      }, IDLE_TIMEOUT_MS);
    };

    scheduleHide();
    const events: (keyof WindowEventMap)[] = ['mousemove', 'mousedown', 'keydown', 'touchstart'];
    events.forEach((ev) => window.addEventListener(ev, scheduleHide, { passive: true }));

    return () => {
      clear();
      events.forEach((ev) => window.removeEventListener(ev, scheduleHide));
    };
  }, [activePlayback, pinnedOpen]);

  return visible;
}
