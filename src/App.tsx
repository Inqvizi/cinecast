import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useTranslation } from 'react-i18next';
import { TopBar, type RoomMode } from './components/TopBar';
import { PlayerStage } from './components/PlayerStage';
import { TransportBar } from './components/TransportBar';
import { getApiBaseUrl, isTauriHost } from './lib/env';

interface HostBootstrap {
  serverPort: number;
  hostToken: string;
  roomKey: string;
  roomPin: string;
  lanUrls: string[];
}

interface HealthResponse {
  status: string;
  version: string;
  port: number;
}

export default function App() {
  const { t } = useTranslation();
  const isHost = isTauriHost();

  const [mode, setMode] = useState<RoomMode>('cinema');
  const [serverPort, setServerPort] = useState<number>(38420);
  const [serverOnline, setServerOnline] = useState(false);
  const [roomPin, setRoomPin] = useState<string | null>(null);
  const [hudVisible, setHudVisible] = useState(false);
  const [isPlaying, setIsPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [volume, setVolume] = useState(0.8);
  const [muted, setMuted] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);

  useEffect(() => {
    let active = true;

    async function bootstrap() {
      let port = 38420;
      if (isHost) {
        try {
          const info = await invoke<HostBootstrap>('get_host_bootstrap');
          if (!active) return;
          port = info.serverPort;
          setServerPort(port);
          setRoomPin(info.roomPin);
        } catch {
          // Retry health probe against default port.
        }
      }

      try {
        const res = await fetch(`${getApiBaseUrl(port)}/api/health`);
        if (res.ok && active) {
          const data = (await res.json()) as HealthResponse;
          setServerPort(data.port);
          setServerOnline(true);
        }
      } catch {
        if (active) {
          setServerOnline(false);
        }
      }
    }

    void bootstrap();
    const timer = window.setInterval(() => {
      void fetch(`${getApiBaseUrl(serverPort)}/api/health`)
        .then((res) => {
          if (active) setServerOnline(res.ok);
        })
        .catch(() => {
          if (active) setServerOnline(false);
        });
    }, 5000);

    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [isHost, serverPort]);

  useEffect(() => {
    const onFullscreenChange = () => {
      setIsFullscreen(Boolean(document.fullscreenElement));
    };
    document.addEventListener('fullscreenchange', onFullscreenChange);
    return () => document.removeEventListener('fullscreenchange', onFullscreenChange);
  }, []);

  const handleToggleFullscreen = useCallback(() => {
    if (!document.fullscreenElement) {
      void document.documentElement.requestFullscreen();
    } else {
      void document.exitFullscreen();
    }
  }, []);

  return (
    <div className="relative h-screen w-screen bg-bg text-text-primary overflow-hidden">
      <TopBar
        mode={mode}
        onModeChange={setMode}
        serverOnline={serverOnline}
        isHost={isHost}
        roomPin={roomPin}
        hudVisible={hudVisible}
        onToggleHud={() => setHudVisible((v) => !v)}
        visible
      />

      <PlayerStage mode={mode} isHost={isHost} />

      {hudVisible && (
        <aside className="fixed top-14 right-3 z-20 w-64 rounded-md border border-border bg-surface/94 p-3 space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-[11px] uppercase tracking-wider font-medium text-text-secondary">
              {t('hud.title')}
            </span>
            <span className="font-metric text-[11px] text-text-muted">:{serverPort}</span>
          </div>
          <div className="h-px bg-border" />
          <p className="text-xs text-text-muted">{t('hud.emptyStream')}</p>
        </aside>
      )}

      <TransportBar
        mode={mode}
        isPlaying={isPlaying}
        currentTime={currentTime}
        duration={0}
        volume={volume}
        muted={muted}
        isFullscreen={isFullscreen}
        visible
        onTogglePlay={() => setIsPlaying((p) => !p)}
        onSeek={setCurrentTime}
        onVolumeChange={(v) => {
          setVolume(v);
          if (v > 0 && muted) setMuted(false);
        }}
        onToggleMute={() => setMuted((m) => !m)}
        onToggleTracks={() => undefined}
        onToggleFullscreen={handleToggleFullscreen}
      />
    </div>
  );
}
