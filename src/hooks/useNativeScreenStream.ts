import { useEffect, useRef, useState } from 'react';
import Hls from 'hls.js';
import { getApiBaseUrl } from '../lib/env';

export interface NativeScreenStatus {
  active: boolean;
  width: number;
  height: number;
  fps: number;
  bitrateMbps: number;
  encoder: string;
  backend: string;
  playlistUrl: string | null;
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
  const hlsRef = useRef<Hls | null>(null);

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

  const shouldPlayNative = Boolean(active && !webrtcActive && status?.active && status.playlistUrl);

  // Attach low-latency hls.js to <video> when native screen capture is live and no WebRTC stream is active.
  useEffect(() => {
    const video = videoRef.current;
    if (!shouldPlayNative || !video || !status?.playlistUrl) {
      hlsRef.current?.destroy();
      hlsRef.current = null;
      return;
    }

    const src = `${getApiBaseUrl(serverPort, remoteBaseUrl)}${status.playlistUrl}`;
    let hls: Hls | null = null;

    if (Hls.isSupported()) {
      hls = new Hls({
        enableWorker: true,
        lowLatencyMode: true,
        liveSyncDurationCount: 1,
        liveMaxLatencyDurationCount: 3,
        backBufferLength: 4,
      });
      hlsRef.current = hls;
      hls.loadSource(src);
      hls.attachMedia(video);
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        void video.play().catch(() => {
          // Autoplay may wait for interaction.
        });
      });
      hls.on(Hls.Events.ERROR, (_event, data) => {
        if (data.fatal) {
          if (data.type === Hls.ErrorTypes.NETWORK_ERROR) {
            hls?.startLoad();
          } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
            hls?.recoverMediaError();
          }
        }
      });
    } else if (video.canPlayType('application/vnd.apple.mpegurl')) {
      video.src = src;
      void video.play().catch(() => undefined);
    }

    return () => {
      hls?.destroy();
      hlsRef.current = null;
    };
  }, [shouldPlayNative, status?.playlistUrl, serverPort, remoteBaseUrl, videoRef]);

  return {
    status,
    nativeActive: shouldPlayNative,
  };
}
