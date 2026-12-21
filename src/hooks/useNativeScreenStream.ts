import { useEffect, useRef, useState } from 'react';
import mpegts from 'mpegts.js';
import { getApiBaseUrl } from '../lib/env';

export interface NativeScreenStatus {
  active: boolean;
  width: number;
  height: number;
  fps: number;
  bitrateMbps: number;
  source: string;
  encoder: string;
  backend: string;
  streamUrl: string | null;
}

interface UseNativeScreenStreamOptions {
  videoRef: React.RefObject<HTMLVideoElement | null>;
  serverPort: number;
  remoteBaseUrl?: string | null;
  active: boolean;
  webrtcActive: boolean;
}

export function useNativeScreenStream({
  videoRef,
  serverPort,
  remoteBaseUrl,
  active,
  webrtcActive,
}: UseNativeScreenStreamOptions) {
  const [status, setStatus] = useState<NativeScreenStatus | null>(null);
  const playerRef = useRef<mpegts.Player | null>(null);

  // Poll host's native screen capture status while in Screen Share mode.
  useEffect(() => {
    if (!active) {
      setStatus(null);
      return;
    }

    let cancelled = false;
    const base = getApiBaseUrl(serverPort, remoteBaseUrl);

    const poll = async () => {
      try {
        const res = await fetch(`${base}/api/screen/status`);
        if (res.ok && !cancelled) {
          const data = (await res.json()) as NativeScreenStatus;
          setStatus(data);
        }
      } catch {
        // Ignore transient network errors while polling.
      }
    };

    void poll();
    const timer = window.setInterval(() => void poll(), 1500);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [active, serverPort, remoteBaseUrl]);

  const shouldPlayNative = Boolean(active && !webrtcActive && status?.active && status.streamUrl);

  // Attach low-latency mpegts.js directly to the host's zero-SSD in-RAM MPEG-TS stream.
  useEffect(() => {
    const video = videoRef.current;
    if (!shouldPlayNative || !video || !status?.streamUrl || !mpegts.isSupported()) {
      if (playerRef.current) {
        playerRef.current.destroy();
        playerRef.current = null;
      }
      return;
    }

    const url = `${getApiBaseUrl(serverPort, remoteBaseUrl)}${status.streamUrl}`;
    const player = mpegts.createPlayer(
      {
        type: 'mpegts',
        isLive: true,
        url,
        hasAudio: false,
      },
      {
        enableWorker: true,
        enableStashBuffer: false,
        stashInitialSize: 128,
        liveBufferLatencyChasing: true,
        liveBufferLatencyMaxLatency: 1.5,
        liveBufferLatencyMinRemain: 0.3,
      }
    );

    playerRef.current = player;
    player.attachMediaElement(video);
    player.load();
    void video.play().catch(() => {
      // Autoplay may wait for user interaction.
    });

    return () => {
      player.pause();
      player.unload();
      player.detachMediaElement();
      player.destroy();
      if (playerRef.current === player) {
        playerRef.current = null;
      }
    };
  }, [shouldPlayNative, status?.streamUrl, serverPort, remoteBaseUrl, videoRef]);

  return {
    status,
    nativeActive: shouldPlayNative,
  };
}
