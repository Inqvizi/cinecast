import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useTranslation } from 'react-i18next';
import { AuthGate } from './components/AuthGate';
import { CornerHud } from './components/CornerHud';
import { DropOverlay } from './components/DropOverlay';
import { GoToTimeModal } from './components/GoToTimeModal';
import { JoinRoomModal } from './components/JoinRoomModal';
import { PlayerStage } from './components/PlayerStage';
import { ScreenShareControls } from './components/ScreenShareControls';
import { SharePopover } from './components/SharePopover';
import { ToastStack, type ToastItem } from './components/ToastStack';
import { TopBar } from './components/TopBar';
import { TrackPopover } from './components/TrackPopover';
import { TransportBar } from './components/TransportBar';
import { useAutoUpdater } from './hooks/useAutoUpdater';
import { useCinemaPlayer } from './hooks/useCinemaPlayer';
import { useIdleControls } from './hooks/useIdleControls';
import { useKeyboardShortcuts } from './hooks/useKeyboardShortcuts';
import { useMpvPlayer } from './hooks/useMpvPlayer';
import { useNativeScreenStream } from './hooks/useNativeScreenStream';
import { useRoomSocket, type AuthCredentials } from './hooks/useRoomSocket';
import { useScreenShare } from './hooks/useScreenShare';
import { getApiBaseUrl, isTauriHost } from './lib/env';
import type { CinemaTransport, RoomMode, TunnelStatus } from './types/protocol';

interface HostBootstrap {
  serverPort: number;
  hostToken: string;
  roomKey: string;
  roomPin: string;
  lanUrls: string[];
}

interface HealthResponse {
  binaries?: {
    mpv?: string | null;
  };
  desktopInstallerAvailable?: boolean;
}

export default function App() {
  const { t } = useTranslation();
  const isTauriApp = isTauriHost();
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const toastIdRef = useRef(0);
  const osdTimerRef = useRef<number | null>(null);

  const [serverPort, setServerPort] = useState(38420);
  const [hostBootstrap, setHostBootstrap] = useState<HostBootstrap | null>(null);
  const [remoteBaseUrl, setRemoteBaseUrl] = useState<string | null>(null);
  const [joinOpen, setJoinOpen] = useState(false);
  const [goToOpen, setGoToOpen] = useState(false);
  const [installerAvailable, setInstallerAvailable] = useState(false);

  const [credentials, setCredentials] = useState<AuthCredentials | null>(() => {
    if (isTauriApp) return null;
    const params = new URLSearchParams(window.location.search);
    const hostToken = params.get('hostToken');
    const isLocalHost =
      window.location.hostname === '127.0.0.1' || window.location.hostname === 'localhost';
    if (hostToken && isLocalHost) {
      return { hostToken, displayName: t('app.roleHost') };
    }
    const key = params.get('key');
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
  const [osdText, setOsdText] = useState<string | null>(null);

  const isRemoteViewer = remoteBaseUrl !== null;
  const isHostEnv = isTauriApp && !isRemoteViewer;

  const pushToast = useCallback((message: string) => {
    const id = ++toastIdRef.current;
    setToasts((prev) => [...prev.slice(-2), { id, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 2600);
  }, []);

  const flashOsd = useCallback((text: string) => {
    setOsdText(text);
    if (osdTimerRef.current !== null) {
      window.clearTimeout(osdTimerRef.current);
    }
    osdTimerRef.current = window.setTimeout(() => {
      setOsdText(null);
    }, 700);
  }, []);

  // Host bootstrap + local binary availability (detect mpv for direct HTTP Range playback).
  useEffect(() => {
    if (!isTauriApp) return;
    let active = true;

    void invoke<HostBootstrap>('get_host_bootstrap')
      .then((info) => {
        if (!active) return;
        setHostBootstrap(info);
        setServerPort(info.serverPort);
        if (!remoteBaseUrl) {
          setCredentials({ hostToken: info.hostToken, displayName: t('app.roleHost') });
        }
        return fetch(`${getApiBaseUrl(info.serverPort)}/api/health`).then((r) =>
          r.ok ? (r.json() as Promise<HealthResponse>) : null
        );
      })
      .then((health) => {
        if (!active || !health) return;
        setInstallerAvailable(Boolean(health.desktopInstallerAvailable));
      })
      .catch(() => {
        pushToast(t('errors.serverUnreachable'));
      });

    return () => {
      active = false;
    };
  }, [isTauriApp, remoteBaseUrl, pushToast, t]);

  // Browser viewers check whether the host has a built Windows desktop installer to download.
  useEffect(() => {
    if (isTauriApp) return;
    let active = true;
    void fetch(`${getApiBaseUrl(serverPort, remoteBaseUrl)}/api/health`)
      .then((r) => (r.ok ? (r.json() as Promise<HealthResponse>) : null))
      .then((health) => {
        if (active && health) {
          setInstallerAvailable(Boolean(health.desktopInstallerAvailable));
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [isTauriApp, serverPort, remoteBaseUrl]);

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
    remoteBaseUrl,
    credentials,
    onAuthError: () => setAuthError(t('auth.invalidPin')),
  });

  const isHost = !isRemoteViewer && (room.role === 'host' || isHostEnv);
  const canControl = isHost || !room.roomState.hostOnlyControl;
  const mode: RoomMode = room.roomState.mode;
  const updater = useAutoUpdater();
  const effectiveTransport: CinemaTransport = 'hls';

  const cinema = useCinemaPlayer({
    videoRef,
    serverPort,
    remoteBaseUrl,
    streamToken: room.streamToken,
    hostToken: hostBootstrap?.hostToken ?? null,
    roomState: room.roomState,
    clock: room.clock,
    active: room.authenticated && mode === 'cinema',
    onControl: (action, mediaTime) => {
      if (canControl) room.sendControl(action, mediaTime);
    },
    onTelemetry: (driftMs, status) => room.sendTelemetry(driftMs, status),
    onError: (msg) => pushToast(msg),
  });

  const mpv = useMpvPlayer({
    active: false,
    serverPort,
    remoteBaseUrl,
    streamToken: room.streamToken,
    mediaInfo: cinema.mediaInfo,
    roomState: room.roomState,
    clock: room.clock,
    volume,
    muted,
    canControl,
    activeAudioTrack: cinema.activeAudioTrack,
    activeSubtitleId: cinema.activeSubtitleId,
    onControl: (action, mediaTime) => {
      if (canControl) room.sendControl(action, mediaTime);
    },
    onTelemetry: (driftMs, status) => room.sendTelemetry(driftMs, status),
    onError: (msg) => pushToast(msg),
  });

  const screen = useScreenShare({
    authenticated: room.authenticated,
    role: isRemoteViewer ? 'viewer' : room.role,
    peerId: room.peerId,
    roomState: room.roomState,
    sendSignal: room.sendSignal,
    sendScreenShareState: room.sendScreenShareState,
    subscribeSignals: room.subscribeSignals,
  });

  const nativeScreen = useNativeScreenStream({
    videoRef,
    serverPort,
    remoteBaseUrl,
    active: room.authenticated && mode === 'screen',
    webrtcActive: screen.activeStream !== null,
  });

  const displayCurrentTime = cinema.currentTime;
  const displayDuration = cinema.duration;
  const displayStatus = cinema.localStatus;
  const displayDriftMs = cinema.localDriftMs;

  const activePlayback =
    (mode === 'cinema' && room.roomState.isPlaying) ||
    (mode === 'screen' && (screen.activeStream !== null || nativeScreen.nativeActive));
  const controlsVisible = useIdleControls(activePlayback, tracksOpen || shareOpen || joinOpen);

  // Load media file or subtitle on local host.
  const handleLoadMediaPath = useCallback(
    async (filePath: string) => {
      if (!isHostEnv) return;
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

      if (
        lower.endsWith('.mkv') ||
        lower.endsWith('.mp4') ||
        lower.endsWith('.mov') ||
        lower.endsWith('.webm')
      ) {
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
    [isHostEnv, cinema, pushToast, t]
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
        const headers: Record<string, string> = {};
        if (hostBootstrap?.hostToken) {
          headers['x-host-token'] = hostBootstrap.hostToken;
        }
        const res = await fetch(`${getApiBaseUrl(serverPort, remoteBaseUrl)}/api/subtitles/upload`, {
          method: 'POST',
          headers,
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
    [serverPort, remoteBaseUrl, hostBootstrap, cinema, pushToast, t]
  );

  // HTML5 drag-and-drop for external .srt/.vtt subtitles (host only).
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
    if (!isHostEnv) return;
    const file = e.dataTransfer.files[0];
    if (!file) return;
    const lower = file.name.toLowerCase();
    if (lower.endsWith('.srt') || lower.endsWith('.vtt')) {
      void handleUploadSrt(file);
    }
  };

  const handleTogglePlay = useCallback(() => {
    if (!canControl || mode !== 'cinema') return;
    const nextPlaying = !room.roomState.isPlaying;
    room.sendControl(nextPlaying ? 'play' : 'pause', displayCurrentTime);
    flashOsd(nextPlaying ? t('transport.play') : t('transport.pause'));
  }, [canControl, mode, room, displayCurrentTime, flashOsd, t]);

  const handleSeek = useCallback(
    (time: number) => {
      if (!canControl || mode !== 'cinema') return;
      const clamped = Math.max(0, displayDuration > 0 ? Math.min(displayDuration, time) : time);
      room.sendControl('seek', clamped);
    },
    [canControl, mode, room, displayDuration]
  );

  const handleSkipRelative = useCallback(
    (deltaSec: number) => {
      if (!canControl || mode !== 'cinema') return;
      const target = Math.max(
        0,
        displayDuration > 0
          ? Math.min(displayDuration, displayCurrentTime + deltaSec)
          : displayCurrentTime + deltaSec
      );
      room.sendControl('seek', target);
      flashOsd(`${deltaSec > 0 ? '+' : ''}${deltaSec}s`);
    },
    [canControl, mode, room, displayCurrentTime, displayDuration, flashOsd]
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

  const resumedFileRef = useRef<string | null>(null);

  // Persist last watched position per movie filename in localStorage (host only).
  useEffect(() => {
    if (!isHostEnv || mode !== 'cinema' || !cinema.mediaInfo) return;
    if (cinema.currentTime < 5) return;
    const key = `cinecast.resume.${cinema.mediaInfo.fileName}`;
    try {
      window.localStorage.setItem(key, String(Math.floor(cinema.currentTime)));
    } catch {
      // Ignore storage errors.
    }
  }, [isHostEnv, mode, cinema.mediaInfo, cinema.currentTime]);

  // Auto-resume saved position once per newly loaded media revision (host only).
  useEffect(() => {
    if (!isHostEnv || mode !== 'cinema' || !cinema.mediaInfo) return;
    const marker = `${cinema.mediaInfo.revision}:${cinema.mediaInfo.fileName}`;
    if (resumedFileRef.current === marker) return;
    resumedFileRef.current = marker;

    const key = `cinecast.resume.${cinema.mediaInfo.fileName}`;
    try {
      const saved = Number(window.localStorage.getItem(key) ?? '0');
      if (Number.isFinite(saved) && saved > 10 && saved < cinema.mediaInfo.duration - 10) {
        room.sendControl('seek', saved);
        const h = Math.floor(saved / 3600);
        const m = Math.floor((saved % 3600) / 60);
        const s = Math.floor(saved % 60);
        const pad = (n: number) => String(n).padStart(2, '0');
        const label = h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
        pushToast(t('goTo.resumed', { time: label }));
      }
    } catch {
      // Ignore storage errors.
    }
  }, [isHostEnv, mode, cinema.mediaInfo, room, pushToast, t]);

  useKeyboardShortcuts({
    enabled: room.authenticated && !joinOpen && !goToOpen,
    onPlayPause: handleTogglePlay,
    onSeekRelative: handleSkipRelative,
    onGoToTime: () => {
      if (canControl && mode === 'cinema' && cinema.mediaInfo) {
        setGoToOpen(true);
      }
    },
    onVolumeDelta: (delta) => {
      setVolume((v) => {
        const next = Math.max(0, Math.min(1, Math.round((v + delta) * 100) / 100));
        flashOsd(`${Math.round(next * 100)}%`);
        return next;
      });
      if (delta > 0 && muted) setMuted(false);
    },
    onToggleMute: () => {
      setMuted((m) => {
        flashOsd(!m ? t('transport.mute') : t('transport.unmute'));
        return !m;
      });
    },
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

  const handleJoinRemote = useCallback(
    (params: { baseUrl: string; key?: string; pin?: string; displayName: string }) => {
      setJoinOpen(false);
      setShareOpen(false);
      setTracksOpen(false);
      setAuthError(null);
      setRemoteBaseUrl(params.baseUrl);
      setCredentials({ key: params.key, pin: params.pin, displayName: params.displayName });
    },
    []
  );

  const handleLeaveRemote = useCallback(() => {
    setRemoteBaseUrl(null);
    setAuthError(null);
    setTracksOpen(false);
    if (hostBootstrap) {
      setCredentials({ hostToken: hostBootstrap.hostToken, displayName: t('app.roleHost') });
    } else {
      setCredentials(null);
    }
  }, [hostBootstrap, t]);

  const subtitleUrl = cinema.activeSubtitle
    ? `${getApiBaseUrl(serverPort, remoteBaseUrl)}${cinema.activeSubtitle.url}`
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

  const transcodeLabel =
    mode === 'cinema' && effectiveTransport === 'hls' && cinema.hlsSeeking
      ? t('transport.hlsSeeking')
      : mode === 'cinema' && effectiveTransport === 'hls' && cinema.mediaInfo?.video.transcoding
        ? `${cinema.mediaInfo.video.codec.toUpperCase()} -> ${cinema.mediaInfo.video.videoEncoder}`
        : null;

  return (
    <div
      className="relative h-screen w-screen bg-bg text-text-primary overflow-hidden"
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
    >
      {!isHostEnv && !room.authenticated && !joinOpen && (
        <AuthGate
          error={authError}
          onSubmit={(pin, displayName) => {
            setAuthError(null);
            setCredentials({ pin, displayName });
          }}
        />
      )}

      <JoinRoomModal
        open={joinOpen}
        onClose={() => setJoinOpen(false)}
        onJoin={handleJoinRemote}
      />

      <GoToTimeModal
        open={goToOpen}
        duration={displayDuration}
        onClose={() => setGoToOpen(false)}
        onJump={(sec) => {
          handleSeek(sec);
          const h = Math.floor(sec / 3600);
          const m = Math.floor((sec % 3600) / 60);
          const s = Math.floor(sec % 60);
          const pad = (n: number) => String(n).padStart(2, '0');
          flashOsd(h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`);
        }}
      />

      <TopBar
        mode={mode}
        onModeChange={(m) => {
          setTracksOpen(false);
          if (m === 'cinema' && screen.isSharing) {
            screen.stopSharing();
          }
          room.sendMode(m);
        }}
        serverOnline={room.connected}
        isHost={isHost}
        mediaTitle={room.roomState.mediaTitle}
        roomPin={isHostEnv ? (hostBootstrap?.roomPin ?? null) : null}
        tunnelActive={tunnelStatus.state === 'active'}
        hudVisible={hudVisible}
        shareOpen={shareOpen}
        isRemoteViewer={isRemoteViewer}
        downloadAppUrl={
          !isTauriApp && installerAvailable
            ? `${getApiBaseUrl(serverPort, remoteBaseUrl)}/api/download/desktop`
            : null
        }
        updateVersion={updater.availableVersion}
        updateInstalling={updater.installing}
        onInstallUpdate={() => void updater.installUpdate()}
        onToggleHud={() => setHudVisible((v) => !v)}
        onToggleShare={() => {
          setTracksOpen(false);
          setShareOpen((v) => !v);
        }}
        onJoinRoom={isTauriApp && !isRemoteViewer ? () => setJoinOpen(true) : undefined}
        onLeaveRoom={isRemoteViewer ? handleLeaveRemote : undefined}
        onOpenFile={isHostEnv ? () => void handleOpenFile() : undefined}
        visible={controlsVisible}
      />

      <PlayerStage
        mode={mode}
        transport={effectiveTransport}
        isHost={isHost}
        hasMedia={cinema.mediaInfo !== null}
        mediaInfo={cinema.mediaInfo}
        mpvRunning={mpv.running}
        screenStream={screen.activeStream}
        nativeScreenActive={nativeScreen.nativeActive}
        activeSubtitle={cinema.activeSubtitle}
        subtitleUrl={subtitleUrl}
        volume={volume}
        muted={muted}
        osdText={osdText}
        videoRef={videoRef}
        onOpenFile={isHostEnv ? () => void handleOpenFile() : undefined}
        onStartShare={isHost ? () => void screen.startSharing() : undefined}
        onJoinRoom={isTauriApp && !isRemoteViewer ? () => setJoinOpen(true) : undefined}
        onReopenMpv={undefined}
        onSwitchToHls={undefined}
        onSubtitleLoad={cinema.reapplySubtitleOffset}
        onStageClick={() => {
          setTracksOpen(false);
          setShareOpen(false);
          if (mode === 'cinema' && cinema.mediaInfo) handleTogglePlay();
        }}
        onDoubleClickZone={(zone) => {
          if (zone === 'left') {
            handleSkipRelative(-10);
          } else if (zone === 'right') {
            handleSkipRelative(10);
          } else {
            handleToggleFullscreen();
          }
        }}
      />

      <CornerHud
        visible={hudVisible}
        participants={room.participants}
        telemetry={mode === 'screen' ? screen.telemetry : cinemaTelemetry}
        localDriftMs={mode === 'cinema' ? displayDriftMs : null}
        localPingMs={room.pingMs}
        localStatus={mode === 'cinema' ? displayStatus : 'synced'}
        serverPort={serverPort}
      />

      <SharePopover
        open={shareOpen && isHostEnv}
        roomPin={hostBootstrap?.roomPin ?? null}
        roomKey={hostBootstrap?.roomKey ?? null}
        lanUrls={hostBootstrap?.lanUrls ?? []}
        tunnelStatus={tunnelStatus}
        hostOnlyControl={room.roomState.hostOnlyControl}
        onStartTunnel={() => void handleStartTunnel()}
        onStopTunnel={() => void handleStopTunnel()}
        onToggleHostOnly={(hostOnly) => room.sendHostOnly(hostOnly)}
        onNotify={pushToast}
      />

      <TrackPopover
        open={tracksOpen && mode === 'cinema'}
        canUpload={isHost}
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
        transport="hls"
        mpvAvailable={false}
        isPlaying={room.roomState.isPlaying}
        canControl={canControl}
        currentTime={displayCurrentTime}
        duration={displayDuration}
        bufferedEnd={cinema.bufferedEnd}
        transcodeLabel={transcodeLabel}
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
        onTransportChange={undefined}
        onTogglePlay={handleTogglePlay}
        onSeek={handleSeek}
        onSkipRelative={handleSkipRelative}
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
