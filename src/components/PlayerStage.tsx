import { useEffect, useRef } from 'react';
import { Film, FolderOpen, LogIn, MonitorPlay, MonitorUp, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { CinemaTransport, MediaInfo, RoomMode, SubtitleTrackInfo } from '../types/protocol';

interface PlayerStageProps {
  mode: RoomMode;
  transport: CinemaTransport;
  isHost: boolean;
  hasMedia: boolean;
  mediaInfo: MediaInfo | null;
  mpvRunning: boolean;
  screenStream: MediaStream | null;
  nativeScreenActive?: boolean;
  activeSubtitle: SubtitleTrackInfo | null;
  subtitleUrl: string | null;
  volume: number;
  muted: boolean;
  osdText: string | null;
  videoRef: React.RefObject<HTMLVideoElement | null>;
  onOpenFile?: () => void;
  onStartShare?: () => void;
  onJoinRoom?: () => void;
  onReopenMpv?: () => void;
  onSwitchToHls?: () => void;
  onSubtitleLoad?: () => void;
  onStageClick?: () => void;
  onDoubleClickZone?: (zone: 'left' | 'center' | 'right') => void;
}

export function PlayerStage({
  mode,
  transport,
  isHost,
  hasMedia,
  mediaInfo,
  mpvRunning,
  screenStream,
  nativeScreenActive,
  activeSubtitle,
  subtitleUrl,
  volume,
  muted,
  osdText,
  videoRef,
  onOpenFile,
  onStartShare,
  onJoinRoom,
  onReopenMpv,
  onSwitchToHls,
  onSubtitleLoad,
  onStageClick,
  onDoubleClickZone,
}: PlayerStageProps) {
  const { t } = useTranslation();
  const clickTimerRef = useRef<number | null>(null);
  const trackRef = useRef<HTMLTrackElement | null>(null);

  // Attach MediaStream in Screen Share mode.
  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;

    if (mode === 'screen') {
      if (video.srcObject !== screenStream) {
        video.srcObject = screenStream;
      }
      if (screenStream) {
        void video.play().catch(() => {
          // Autoplay may wait for interaction.
        });
      }
    } else if (video.srcObject) {
      video.srcObject = null;
    }
  }, [mode, screenStream, videoRef]);

  // Apply independent local volume / mute (host screen preview is always muted to avoid echo).
  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    video.volume = Math.max(0, Math.min(1, volume));
    video.muted = mode === 'screen' && isHost ? true : muted;
  }, [volume, muted, mode, isHost, videoRef]);

  useEffect(() => {
    return () => {
      if (clickTimerRef.current !== null) {
        window.clearTimeout(clickTimerRef.current);
      }
    };
  }, []);

  const handleVideoClick = () => {
    if (clickTimerRef.current !== null) {
      window.clearTimeout(clickTimerRef.current);
      clickTimerRef.current = null;
      return;
    }
    clickTimerRef.current = window.setTimeout(() => {
      clickTimerRef.current = null;
      onStageClick?.();
    }, 200);
  };

  const handleVideoDoubleClick = (e: React.MouseEvent<HTMLVideoElement>) => {
    if (clickTimerRef.current !== null) {
      window.clearTimeout(clickTimerRef.current);
      clickTimerRef.current = null;
    }
    const rect = e.currentTarget.getBoundingClientRect();
    const rel = (e.clientX - rect.left) / Math.max(1, rect.width);
    const zone = rel < 0.3 ? 'left' : rel > 0.7 ? 'right' : 'center';
    onDoubleClickZone?.(zone);
  };

  // Ensure only the active <track> element is switched to 'showing' so browsers render cues
  // and duplicate track titles (e.g. multiple "Full" tracks) never collide.
  useEffect(() => {
    const video = videoRef.current;
    if (!video || mode !== 'cinema') return;
    const syncTrackModes = () => {
      const targetTrack = trackRef.current?.track ?? null;
      for (let i = 0; i < video.textTracks.length; i++) {
        const tr = video.textTracks[i];
        tr.mode = activeSubtitle && targetTrack && tr === targetTrack ? 'showing' : 'disabled';
      }
    };
    syncTrackModes();
    const onAddTrack = () => syncTrackModes();
    video.textTracks.addEventListener('addtrack', onAddTrack);
    return () => {
      video.textTracks.removeEventListener('addtrack', onAddTrack);
    };
  }, [mode, activeSubtitle, subtitleUrl, videoRef]);

  const showMpvPanel = mode === 'cinema' && hasMedia && transport === 'mpv';
  const showVideo =
    (mode === 'cinema' && hasMedia && transport === 'hls') ||
    (mode === 'screen' && (screenStream !== null || Boolean(nativeScreenActive)));

  return (
    <main className="relative w-full h-full bg-bg flex items-center justify-center overflow-hidden">
      <video
        ref={videoRef}
        playsInline
        crossOrigin="anonymous"
        onClick={handleVideoClick}
        onDoubleClick={handleVideoDoubleClick}
        className={`w-full h-full object-contain bg-bg ${showVideo ? 'block' : 'hidden'}`}
      >
        {mode === 'cinema' && activeSubtitle && subtitleUrl && (
          <track
            ref={trackRef}
            key={activeSubtitle.id}
            kind="subtitles"
            src={subtitleUrl}
            srcLang={activeSubtitle.language}
            label={activeSubtitle.title}
            default
            onLoad={() => {
              const video = videoRef.current;
              const targetTrack = trackRef.current?.track ?? null;
              if (video && targetTrack) {
                for (let i = 0; i < video.textTracks.length; i++) {
                  const tr = video.textTracks[i];
                  tr.mode = tr === targetTrack ? 'showing' : 'disabled';
                }
              }
              onSubtitleLoad?.();
            }}
          />
        )}
      </video>

      {/* Minimal utilitarian OSD flash (mpv/VLC-style) */}
      {osdText && (
        <div className="fixed top-14 left-4 z-30 px-2.5 py-1 rounded border border-border-active bg-surface/92 font-metric text-xs text-text-primary pointer-events-none">
          {osdText}
        </div>
      )}

      {showMpvPanel && mediaInfo && (
        <div className="w-full max-w-md mx-6 rounded-md border border-border bg-surface p-5 space-y-4">
          <div className="flex items-start justify-between gap-3">
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="w-9 h-9 rounded bg-elevated border border-border flex items-center justify-center text-accent shrink-0">
                <MonitorPlay size={18} strokeWidth={1.75} />
              </div>
              <div className="min-w-0">
                <div className="font-metric text-[10px] tracking-wider text-accent">
                  {t('stage.mpvBadge')}
                </div>
                <p className="text-xs font-medium text-text-primary truncate">
                  {mediaInfo.fileName}
                </p>
              </div>
            </div>
            <span
              className="w-2 h-2 rounded-full shrink-0 mt-1.5"
              style={{
                backgroundColor: mpvRunning ? 'var(--color-status-ok)' : 'var(--color-status-warn)',
              }}
            />
          </div>

          <div className="rounded border border-border bg-bg px-3 py-2 flex items-center justify-between font-metric text-[11px] text-text-secondary">
            <span>{mediaInfo.video.codec.toUpperCase()}</span>
            <span>
              {mediaInfo.video.width}x{mediaInfo.video.height}
            </span>
            <span>{Math.round(mediaInfo.video.fps)} fps</span>
            <span>{mediaInfo.audioTracks.length} audio</span>
          </div>

          <p className="text-xs text-text-secondary">
            {mpvRunning ? t('stage.mpvRunning') : t('stage.mpvClosed')}
          </p>

          <div className="flex items-center gap-2">
            {onReopenMpv && (
              <button
                type="button"
                onClick={onReopenMpv}
                className="flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded bg-accent text-[#0B0C0E] hover:bg-accent-hover transition-colors cursor-pointer"
              >
                <RefreshCw size={13} strokeWidth={1.75} />
                <span>{t('stage.mpvReopen')}</span>
              </button>
            )}
            {onSwitchToHls && (
              <button
                type="button"
                onClick={onSwitchToHls}
                className="flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded border border-border hover:border-border-active text-text-secondary hover:text-text-primary transition-colors cursor-pointer"
              >
                <span>{t('stage.mpvSwitchHls')}</span>
              </button>
            )}
          </div>
        </div>
      )}

      {!showVideo && !showMpvPanel && (
        <div className="flex flex-col items-center text-center max-w-md px-6 gap-4">
          <div className="w-11 h-11 rounded-md bg-surface border border-border flex items-center justify-center text-text-secondary">
            {mode === 'cinema' ? (
              <Film size={20} strokeWidth={1.75} />
            ) : (
              <MonitorUp size={20} strokeWidth={1.75} />
            )}
          </div>

          <div className="space-y-1.5">
            <h1 className="text-sm font-medium text-text-primary">
              {isHost
                ? mode === 'cinema'
                  ? t('stage.idleCinemaTitle')
                  : t('stage.idleScreenTitle')
                : t('stage.waitingForHost')}
            </h1>
            <p className="text-xs leading-relaxed text-text-secondary">
              {mode === 'cinema' ? t('stage.idleCinemaSubtitle') : t('stage.idleScreenSubtitle')}
            </p>
          </div>

          <div className="flex items-center gap-2">
            {isHost && mode === 'cinema' && onOpenFile && (
              <button
                type="button"
                onClick={onOpenFile}
                className="flex items-center gap-2 px-3.5 py-2 text-xs font-medium rounded bg-accent text-[#0B0C0E] hover:bg-accent-hover transition-colors cursor-pointer"
              >
                <FolderOpen size={14} strokeWidth={1.75} />
                <span>{t('stage.openFileAction')}</span>
              </button>
            )}

            {isHost && mode === 'screen' && onStartShare && (
              <button
                type="button"
                onClick={onStartShare}
                className="flex items-center gap-2 px-3.5 py-2 text-xs font-medium rounded bg-accent text-[#0B0C0E] hover:bg-accent-hover transition-colors cursor-pointer"
              >
                <MonitorUp size={14} strokeWidth={1.75} />
                <span>{t('stage.startShareAction')}</span>
              </button>
            )}

            {isHost && onJoinRoom && (
              <button
                type="button"
                onClick={onJoinRoom}
                className="flex items-center gap-2 px-3.5 py-2 text-xs font-medium rounded border border-border hover:border-border-active text-text-secondary hover:text-text-primary transition-colors cursor-pointer"
              >
                <LogIn size={14} strokeWidth={1.75} />
                <span>{t('topbar.joinRoom')}</span>
              </button>
            )}
          </div>
        </div>
      )}
    </main>
  );
}
