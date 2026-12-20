import { useEffect } from 'react';
import { Film, FolderOpen, MonitorUp } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { RoomMode, SubtitleTrackInfo } from '../types/protocol';

interface PlayerStageProps {
  mode: RoomMode;
  isHost: boolean;
  hasMedia: boolean;
  screenStream: MediaStream | null;
  activeSubtitle: SubtitleTrackInfo | null;
  subtitleUrl: string | null;
  volume: number;
  muted: boolean;
  videoRef: React.RefObject<HTMLVideoElement | null>;
  onOpenFile?: () => void;
  onStartShare?: () => void;
  onStageClick?: () => void;
}

export function PlayerStage({
  mode,
  isHost,
  hasMedia,
  screenStream,
  activeSubtitle,
  subtitleUrl,
  volume,
  muted,
  videoRef,
  onOpenFile,
  onStartShare,
  onStageClick,
}: PlayerStageProps) {
  const { t } = useTranslation();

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

  const showVideo = (mode === 'cinema' && hasMedia) || (mode === 'screen' && screenStream !== null);

  return (
    <main className="relative w-full h-full bg-bg flex items-center justify-center overflow-hidden">
      <video
        ref={videoRef}
        playsInline
        crossOrigin="anonymous"
        onClick={onStageClick}
        className={`w-full h-full object-contain bg-bg ${showVideo ? 'block' : 'hidden'}`}
      >
        {mode === 'cinema' && activeSubtitle && subtitleUrl && (
          <track
            key={activeSubtitle.id}
            kind="subtitles"
            src={subtitleUrl}
            srcLang={activeSubtitle.language}
            label={activeSubtitle.title}
            default
          />
        )}
      </video>

      {!showVideo && (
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
        </div>
      )}
    </main>
  );
}
