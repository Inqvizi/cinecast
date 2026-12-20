import {
  Lock,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  Subtitles,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { RoomMode } from '../types/protocol';

interface TransportBarProps {
  mode: RoomMode;
  isPlaying: boolean;
  canControl: boolean;
  currentTime: number;
  duration: number;
  volume: number;
  muted: boolean;
  isFullscreen: boolean;
  tracksOpen: boolean;
  visible: boolean;
  screenControls?: React.ReactNode;
  onTogglePlay: () => void;
  onSeek: (time: number) => void;
  onVolumeChange: (volume: number) => void;
  onToggleMute: () => void;
  onToggleTracks: () => void;
  onToggleFullscreen: () => void;
}

function formatTimecode(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) {
    return '00:00';
  }
  const total = Math.floor(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

export function TransportBar({
  mode,
  isPlaying,
  canControl,
  currentTime,
  duration,
  volume,
  muted,
  isFullscreen,
  tracksOpen,
  visible,
  screenControls,
  onTogglePlay,
  onSeek,
  onVolumeChange,
  onToggleMute,
  onToggleTracks,
  onToggleFullscreen,
}: TransportBarProps) {
  const { t } = useTranslation();
  const effectiveVolume = muted ? 0 : volume;

  return (
    <footer
      className={`fixed inset-x-0 bottom-0 z-30 border-t border-border bg-surface/94 px-3 py-2 flex flex-col gap-1.5 transition-opacity duration-200 ${
        visible ? 'opacity-100' : 'opacity-0 pointer-events-none'
      }`}
    >
      {mode === 'cinema' && (
        <input
          type="range"
          min={0}
          max={duration > 0 ? duration : 1}
          step={0.1}
          disabled={!canControl}
          value={Math.min(currentTime, duration > 0 ? duration : 1)}
          onChange={(e) => onSeek(Number(e.target.value))}
          aria-label={t('transport.seek')}
          className="cc-slider w-full disabled:opacity-50"
        />
      )}

      <div className="flex items-center justify-between gap-3 min-h-7 flex-wrap">
        {/* Left: Play/Pause + Timecode or LIVE + Screen controls */}
        <div className="flex items-center gap-2.5 min-w-0 flex-wrap">
          {mode === 'cinema' ? (
            <>
              <button
                type="button"
                disabled={!canControl}
                onClick={onTogglePlay}
                title={
                  !canControl
                    ? t('transport.controlsLocked')
                    : isPlaying
                      ? t('transport.pause')
                      : t('transport.play')
                }
                aria-label={isPlaying ? t('transport.pause') : t('transport.play')}
                className="w-7 h-7 flex items-center justify-center rounded text-text-primary hover:bg-elevated transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed"
              >
                {!canControl ? (
                  <Lock size={14} strokeWidth={1.75} />
                ) : isPlaying ? (
                  <Pause size={15} strokeWidth={1.75} />
                ) : (
                  <Play size={15} strokeWidth={1.75} />
                )}
              </button>
              <div className="font-metric text-xs text-text-secondary flex items-center gap-1">
                <span className="text-text-primary">{formatTimecode(currentTime)}</span>
                <span className="text-text-muted">/</span>
                <span>{formatTimecode(duration)}</span>
              </div>
            </>
          ) : (
            <>
              <div className="flex items-center gap-1.5 px-2 py-0.5 rounded bg-bg border border-border">
                <span className="w-1.5 h-1.5 rounded-full bg-status-error" />
                <span className="font-metric text-[11px] font-medium tracking-wider text-text-primary">
                  {t('transport.live')}
                </span>
              </div>
              {screenControls}
            </>
          )}
        </div>

        {/* Right: Local Volume + Tracks + Fullscreen */}
        <div className="flex items-center gap-2 shrink-0">
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={onToggleMute}
              title={muted ? t('transport.unmute') : t('transport.mute')}
              aria-label={muted ? t('transport.unmute') : t('transport.mute')}
              className="w-7 h-7 flex items-center justify-center rounded text-text-secondary hover:text-text-primary hover:bg-elevated transition-colors cursor-pointer"
            >
              {muted || volume === 0 ? (
                <VolumeX size={15} strokeWidth={1.75} />
              ) : (
                <Volume2 size={15} strokeWidth={1.75} />
              )}
            </button>
            <input
              type="range"
              min={0}
              max={1}
              step={0.01}
              value={effectiveVolume}
              onChange={(e) => onVolumeChange(Number(e.target.value))}
              aria-label={t('transport.volume')}
              className="cc-slider w-20"
            />
            <span className="font-metric text-[11px] text-text-muted w-8 text-right">
              {Math.round(effectiveVolume * 100)}%
            </span>
          </div>

          <div className="h-4 w-px bg-border" />

          {mode === 'cinema' && (
            <button
              type="button"
              onClick={onToggleTracks}
              title={t('transport.tracks')}
              aria-label={t('transport.tracks')}
              aria-pressed={tracksOpen}
              className={`w-7 h-7 flex items-center justify-center rounded transition-colors cursor-pointer ${
                tracksOpen
                  ? 'bg-elevated text-accent'
                  : 'text-text-secondary hover:text-text-primary hover:bg-elevated'
              }`}
            >
              <Subtitles size={15} strokeWidth={1.75} />
            </button>
          )}

          <button
            type="button"
            onClick={onToggleFullscreen}
            title={isFullscreen ? t('transport.exitFullscreen') : t('transport.fullscreen')}
            aria-label={isFullscreen ? t('transport.exitFullscreen') : t('transport.fullscreen')}
            className="w-7 h-7 flex items-center justify-center rounded text-text-secondary hover:text-text-primary hover:bg-elevated transition-colors cursor-pointer"
          >
            {isFullscreen ? (
              <Minimize2 size={15} strokeWidth={1.75} />
            ) : (
              <Maximize2 size={15} strokeWidth={1.75} />
            )}
          </button>
        </div>
      </div>
    </footer>
  );
}
