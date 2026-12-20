import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useTranslation } from 'react-i18next';
import { AuthGate } from './components/AuthGate';
import { CornerHud } from './components/CornerHud';
import { DropOverlay } from './components/DropOverlay';
import { PlayerStage } from './components/PlayerStage';
import { ScreenShareControls } from './components/ScreenShareControls';
import { SharePopover } from './components/SharePopover';
import { ToastStack, type ToastItem } from './components/ToastStack';
import { TopBar } from './components/TopBar';
import { TrackPopover } from './components/TrackPopover';
import { TransportBar } from './components/TransportBar';
import { useCinemaPlayer } from './hooks/useCinemaPlayer';
import { useIdleControls } from './hooks/useIdleControls';
import { useKeyboardShortcuts } from './hooks/useKeyboardShortcuts';
import { useRoomSocket, type AuthCredentials } from './hooks/useRoomSocket';
import { useScreenShare } from './hooks/useScreenShare';
import { getApiBaseUrl, isTauriHost } from './lib/env';
import type { RoomMode, TunnelStatus } from './types/protocol';

interface HostBootstrap {
  serverPort: number;
  hostToken: string;
  roomKey: string;
  roomPin: string;
  lanUrls: string[];
}

export default function App() {
  const { t } = useTranslation();
  const isHostEnv = isTauriHost();
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const toastIdRef = useRef(0);

  const [serverPort, setServerPort] = useState(38420);
  const [roomPin, setRoomPin] = useState<string | null>(null);
  const [roomKey, setRoomKey] = useState<string | null>(null);
  const [lanUrls, setLanUrls] = useState<string[]>([]);
  const [credentials, setCredentials] = useState<AuthCredentials | null>(() => {
    if (isHostEnv) return null;
    const key = new URLSearchParams(window.location.search).get('key');
    return key ? { key, displayName: t('auth.namePlaceholder') } : null;
  });
  const [authError, setAuthError] = useState<string | null>(null);

  const [hudVisible, setHudVisible] = useState(false);
  const [tracksOpen, setTracksOpen] = useState(false);
  const [shareOpen, setShareOpen] = useState(false);
  const [dragActive, setDragActive] = useState(false);
  const [volume, setVolume] = useState(0.8);
  const [muted, setMuted] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [tunnelStatus, setTunnelStatus] = useState<TunnelStatus>({ state: 'stopped' });
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  const pushToast = useCallback((message: string) => {
    const id = ++toastIdRef.current;
    setToasts((prev) => [...prev.slice(-2), { id, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 2400);
  }, []);

  // Host bootstrap over Tauri IPC.
  useEffect(() => {
    if (!isHostEnv) return;
    let active = true;

    void invoke<HostBootstrap>('get_host_bootstrap')
      .then((info) => {
        if (!active) return;
        setServerPort(info.serverPort);
        setRoomPin(info.roomPin);
        setRoomKey(info.roomKey);
        setLanUrls(info.lanUrls);
        setCredentials({ hostToken: info.hostToken, displayName: t('app.roleHost') });
      })
      .catch(() => {
        pushToast(t('errors.serverUnreachable'));
      });

    return () => {
      active = false;
    };
  }, [isHostEnv, pushToast, t]);

  // Poll Cloudflare tunnel status on host while starting/active.
  useEffect(() => {
    if (!isHostEnv) return;
    if (tunnelStatus.state !== 'starting' && tunnelStatus.state !== 'active') return;
    const timer = window.setInterval(() => {
      void invoke<TunnelStatus>('get_tunnel_status')
        .then(setTunnelStatus)
        .catch(() => undefined);
    }, 1500);
    return () => window.clearInterval(timer);
  }, [isHostEnv, tunnelStatus.state]);

  const room = useRoomSocket({
    serverPort,
    credentials,
    onAuthError: () => setAuthError(t('auth.invalidPin')),
  });

  const isHost = room.role === 'host' || isHostEnv;
  const canControl = isHost || !room.roomState.hostOnlyControl;
  const mode: RoomMode = room.roomState.mode;

  const cinema = useCinemaPlayer({
    videoRef,
    serverPort,
    roomState: room.roomState,
    clock: room.clock,
    active: room.authenticated && mode === 'cinema',
    onControl: (action, mediaTime) => {
      if (canControl) room.sendControl(action, mediaTime);
    },
    onTelemetry: (driftMs, status) => room.sendTelemetry(driftMs, status),
  });

  const screen = useScreenShare({
    authenticated: room.authenticated,
    role: room.role,
    peerId: room.peerId,
    roomState: room.roomState,
    sendSignal: room.sendSignal,
    sendScreenShareState: room.sendScreenShareState,
    subscribeSignals: room.subscribeSignals,
  });

  const activePlayback =
    (mode === 'cinema' && room.roomState.isPlaying) ||
    (mode === 'screen' && screen.activeStream !== null);
  const controlsVisible = useIdleControls(activePlayback, tracksOpen || shareOpen);

  // Load media file or subtitle on host.
  const handleLoadMediaPath = useCallback(
    async (filePath: string) => {
      const lower = filePath.toLowerCase();
      if (lower.endsWith('.srt') || lower.endsWith('.vtt')) {
        try {
          const track = await invoke<{ id: string }>('upload_local_subtitle', { path: filePath });
          await cinema.refreshMediaInfo();
          cinema.setActiveSubtitleId(track.id);
        } catch (err) {
          pushToast(String(err));
        }
        return;
      }

      if (lower.endsWith('.mkv') || lower.endsWith('.mp4') || lower.endsWith('.mov') || lower.endsWith('.webm')) {
        try {
          await invoke('load_media_path', { path: filePath });
          await cinema.refreshMediaInfo();
        } catch (err) {
          pushToast(String(err));
        }
        return;
      }

      pushToast(t('errors.unsupportedFile'));
    },
    [cinema, pushToast, t]
  );

  const handleOpenFile = useCallback(async () => {
    if (!isHostEnv) return;
    try {
      const selected = await invoke<string | null>('pick_media_file');
      if (selected) {
        await handleLoadMediaPath(selected);
      }
    } catch (err) {
      pushToast(String(err));
    }
  }, [isHostEnv, handleLoadMediaPath, pushToast]);

  // Listen for native Tauri drag-and-drop file paths.
  useEffect(() => {
    if (!isHostEnv) return;
    let unlisten: (() => void) | null = null;
    void listen<string[]>('cinecast://file-drop', (event) => {
      const first = event.payload[0];
      if (first) void handleLoadMediaPath(first);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, [isHostEnv, handleLoadMediaPath]);

  const handleUploadSrt = useCallback(
    async (file: File) => {
      const form = new FormData();
      form.append('file', file);
      try {
        const res = await fetch(`${getApiBaseUrl(serverPort)}/api/subtitles/upload`, {
          method: 'POST',
          body: form,
        });
        if (res.ok) {
          const track = (await res.json()) as { id: string };
          await cinema.refreshMediaInfo();
          cinema.setActiveSubtitleId(track.id);
        }
      } catch {
        pushToast(t('errors.serverUnreachable'));
      }
    },
    [serverPort, cinema, pushToast, t]
  );

  // Browser HTML5 drag-and-drop for external .srt/.vtt subtitles.
  const handleDragOver = (e: React.DragEvent) => {
    e.preventDefault();
    if (!dragActive) setDragActive(true);
  };

  const handleDragLeave = (e: React.DragEvent) => {
    if (e.currentTarget === e.target) setDragActive(false);
  };

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setDragActive(false);
    const file = e.dataTransfer.files[0];
    if (!file) return;
    const lower = file.name.toLowerCase();
    if (lower.endsWith('.srt') || lower.endsWith('.vtt')) {
      void handleUploadSrt(file);
    } else if (!isHostEnv) {
      pushToast(t('errors.unsupportedFile'));
    }
  };

  const handleTogglePlay = useCallback(() => {
    if (!canControl || mode !== 'cinema') return;
    room.sendControl(room.roomState.isPlaying ? 'pause' : 'play', cinema.currentTime);
  }, [canControl, mode, room, cinema.currentTime]);

  const handleSeek = useCallback(
    (time: number) => {
      if (!canControl || mode !== 'cinema') return;
      room.sendControl('seek', Math.max(0, time));
    },
    [canControl, mode, room]
  );

  const handleToggleFullscreen = useCallback(() => {
    if (!document.fullscreenElement) {
      void document.documentElement.requestFullscreen();
    } else {
      void document.exitFullscreen();
    }
  }, []);

  useEffect(() => {
    const onFs = () => setIsFullscreen(Boolean(document.fullscreenElement));
    document.addEventListener('fullscreenchange', onFs);
    return () => document.removeEventListener('fullscreenchange', onFs);
  }, []);

  useKeyboardShortcuts({
    enabled: room.authenticated,
    onPlayPause: handleTogglePlay,
    onSeekRelative: (delta) => handleSeek(cinema.currentTime + delta),
    onVolumeDelta: (delta) => {
      setVolume((v) => Math.max(0, Math.min(1, Math.round((v + delta) * 100) / 100)));
      if (delta > 0 && muted) setMuted(false);
    },
    onToggleMute: () => setMuted((m) => !m),
    onToggleFullscreen: handleToggleFullscreen,
    onToggleHud: () => setHudVisible((v) => !v),
  });

  const handleStartTunnel = useCallback(async () => {
    if (!isHostEnv) return;
    try {
      setTunnelStatus({ state: 'starting' });
      const status = await invoke<TunnelStatus>('start_tunnel');
      setTunnelStatus(status);
    } catch (err) {
      setTunnelStatus({ state: 'error', message: String(err) });
      pushToast(String(err));
    }
  }, [isHostEnv, pushToast]);

  const handleStopTunnel = useCallback(async () => {
    if (!isHostEnv) return;
    try {
      const status = await invoke<TunnelStatus>('stop_tunnel');
      setTunnelStatus(status);
    } catch {
      setTunnelStatus({ state: 'stopped' });
    }
  }, [isHostEnv]);

  const subtitleUrl = cinema.activeSubtitle
    ? `${getApiBaseUrl(serverPort)}${cinema.activeSubtitle.url}`
    : null;

  const cinemaTelemetry =
    mode === 'cinema' && cinema.mediaInfo
      ? {
          width: cinema.mediaInfo.video.width,
          height: cinema.mediaInfo.video.height,
          fps: cinema.mediaInfo.video.fps,
          bitrateMbps: 0,
          rttMs: room.pingMs,
        }
      : null;

  return (
    <div
      className="relative h-screen w-screen bg-bg text-text-primary overflow-hidden"
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
    >
      {!isHostEnv && !room.authenticated && (
        <AuthGate
          error={authError}
          onSubmit={(pin, displayName) => {
            setAuthError(null);
            setCredentials({ pin, displayName });
          }}
        />
      )}

      <TopBar
        mode={mode}
        onModeChange={(m) => {
          setTracksOpen(false);
          room.sendMode(m);
        }}
        serverOnline={room.connected}
        isHost={isHost}
        canControl={canControl}
        mediaTitle={room.roomState.mediaTitle}
        roomPin={isHost ? roomPin : null}
        tunnelActive={tunnelStatus.state === 'active'}
        hudVisible={hudVisible}
        shareOpen={shareOpen}
        onToggleHud={() => setHudVisible((v) => !v)}
        onToggleShare={() => {
          setTracksOpen(false);
          setShareOpen((v) => !v);
        }}
        onOpenFile={isHostEnv ? () => void handleOpenFile() : undefined}
        visible={controlsVisible}
      />

      <PlayerStage
        mode={mode}
        isHost={isHost}
        hasMedia={cinema.mediaInfo !== null}
        screenStream={screen.activeStream}
        activeSubtitle={cinema.activeSubtitle}
        subtitleUrl={subtitleUrl}
        volume={volume}
        muted={muted}
        videoRef={videoRef}
        onOpenFile={isHostEnv ? () => void handleOpenFile() : undefined}
        onStartShare={isHost ? () => void screen.startSharing() : undefined}
        onStageClick={() => {
          setTracksOpen(false);
          setShareOpen(false);
          if (mode === 'cinema' && cinema.mediaInfo) handleTogglePlay();
        }}
      />

      <CornerHud
        visible={hudVisible}
        participants={room.participants}
        telemetry={mode === 'screen' ? screen.telemetry : cinemaTelemetry}
        localDriftMs={mode === 'cinema' ? cinema.localDriftMs : null}
        localPingMs={room.pingMs}
        localStatus={mode === 'cinema' ? cinema.localStatus : 'synced'}
        serverPort={serverPort}
      />

      <SharePopover
        open={shareOpen && isHost}
        roomPin={roomPin}
        roomKey={roomKey}
        lanUrls={lanUrls}
        tunnelStatus={tunnelStatus}
        hostOnlyControl={room.roomState.hostOnlyControl}
        onStartTunnel={() => void handleStartTunnel()}
        onStopTunnel={() => void handleStopTunnel()}
        onToggleHostOnly={(hostOnly) => room.sendHostOnly(hostOnly)}
        onNotify={pushToast}
      />

      <TrackPopover
        open={tracksOpen && mode === 'cinema'}
        mediaInfo={cinema.mediaInfo}
        activeAudioTrack={cinema.activeAudioTrack}
        activeSubtitleId={cinema.activeSubtitleId}
        fontSize={cinema.subtitleFontSize}
        offsetSec={cinema.subtitleOffsetSec}
        onSelectAudio={cinema.selectAudioTrack}
        onSelectSubtitle={cinema.setActiveSubtitleId}
        onFontSizeChange={cinema.setSubtitleFontSize}
        onOffsetChange={cinema.setSubtitleOffsetSec}
        onUploadSrt={(file) => void handleUploadSrt(file)}
      />

      <TransportBar
        mode={mode}
        isPlaying={room.roomState.isPlaying}
        canControl={canControl}
        currentTime={cinema.currentTime}
        duration={cinema.duration}
        volume={volume}
        muted={muted}
        isFullscreen={isFullscreen}
        tracksOpen={tracksOpen}
        visible={controlsVisible}
        screenControls={
          isHost && mode === 'screen' ? (
            <ScreenShareControls
              isSharing={screen.isSharing}
              resolution={screen.resolution}
              contentHint={screen.contentHint}
              maxBitrateMbps={screen.maxBitrateMbps}
              onResolutionChange={screen.setResolution}
              onContentHintChange={screen.setContentHint}
              onBitrateChange={screen.setMaxBitrateMbps}
              onStart={() => void screen.startSharing()}
              onStop={screen.stopSharing}
            />
          ) : undefined
        }
        onTogglePlay={handleTogglePlay}
        onSeek={handleSeek}
        onVolumeChange={(v) => {
          setVolume(v);
          if (v > 0 && muted) setMuted(false);
        }}
        onToggleMute={() => setMuted((m) => !m)}
        onToggleTracks={() => {
          setShareOpen(false);
          setTracksOpen((v) => !v);
        }}
        onToggleFullscreen={handleToggleFullscreen}
      />

      <DropOverlay visible={dragActive} />
      <ToastStack toasts={toasts} />
    </div>
  );
}
