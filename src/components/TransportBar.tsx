import { useRef, useState } from 'react';
import {
  Lock,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  RotateCcw,
  RotateCw,
  Subtitles,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { CinemaTransport, RoomMode } from '../types/protocol';

interface TransportBarProps {
  mode: RoomMode;
  transport: CinemaTransport;
  mpvAvailable: boolean;
  isPlaying: boolean;
  canControl: boolean;
  currentTime: number;
  duration: number;
  bufferedEnd: number;
  transcodeLabel: string | null;
  volume: number;
  muted: boolean;
  isFullscreen: boolean;
  tracksOpen: boolean;
  visible: boolean;
  screenControls?: React.ReactNode;
  onTransportChange?: (transport: CinemaTransport) => void;
  onTogglePlay: () => void;
  onSeek: (time: number) => void;
  onSkipRelative: (deltaSec: number) => void;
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
  transport,
  mpvAvailable,
  isPlaying,
  canControl,
  currentTime,
  duration,
  bufferedEnd,
  transcodeLabel,
  volume,
  muted,
  isFullscreen,
  tracksOpen,
  visible,
  screenControls,
  onTransportChange,
  onTogglePlay,
  onSeek,
  onSkipRelative,
  onVolumeChange,
  onToggleMute,
  onToggleTracks,
  onToggleFullscreen,
}: TransportBarProps) {
  const { t } = useTranslation();
  const trackRef = useRef<HTMLDivElement | null>(null);
  const [dragging, setDragging] = useState(false);
  const [scrubTime, setScrubTime] = useState(0);
  const [hoverPercent, setHoverPercent] = useState<number | null>(null);

  const effectiveVolume = muted ? 0 : volume;
  const safeDuration = duration > 0 ? duration : 0;
  const displayTime = dragging ? scrubTime : currentTime;
  const playedPct = safeDuration > 0 ? Math.min(100, Math.max(0, (displayTime / safeDuration) * 100)) : 0;
  const bufferedPct = safeDuration > 0 ? Math.min(100, Math.max(0, (bufferedEnd / safeDuration) * 100)) : 0;

  const percentFromClientX = (clientX: number): number => {
    const el = trackRef.current;
    if (!el) return 0;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!canControl || safeDuration <= 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const pct = percentFromClientX(e.clientX);
    setDragging(true);
    setScrubTime(pct * safeDuration);
    setHoverPercent(pct * 100);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (safeDuration <= 0) return;
    const pct = percentFromClientX(e.clientX);
    setHoverPercent(pct * 100);
    if (dragging) {
      setScrubTime(pct * safeDuration);
    }
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragging) return;
    const pct = percentFromClientX(e.clientX);
    const target = pct * safeDuration;
    setDragging(false);
    onSeek(target);
  };

  return (
    <footer
      className={`fixed inset-x-0 bottom-0 z-30 border-t border-border bg-surface/94 px-3 py-2 flex flex-col gap-1.5 transition-opacity duration-200 ${
        visible ? 'opacity-100' : 'opacity-0 pointer-events-none'
      }`}
    >
      {mode === 'cinema' && (
        <div
          ref={trackRef}
          role="slider"
          aria-label={t('transport.seek')}
          aria-valuemin={0}
          aria-valuemax={Math.floor(safeDuration)}
          aria-valuenow={Math.floor(displayTime)}
          tabIndex={canControl ? 0 : -1}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerLeave={() => {
            if (!dragging) setHoverPercent(null);
          }}
          className={`relative h-4 flex items-center group ${
            canControl && safeDuration > 0 ? 'cursor-pointer' : 'cursor-default opacity-50'
          }`}
        >
          {/* Hover timecode tooltip */}
          {hoverPercent !== null && safeDuration > 0 && (
            <div
              className="absolute -top-6 -translate-x-1/2 px-1.5 py-0.5 rounded bg-elevated border border-border-active font-metric text-[10px] text-text-primary pointer-events-none"
              style={{ left: `${Math.min(96, Math.max(4, hoverPercent))}%` }}
            >
              {formatTimecode((hoverPercent / 100) * safeDuration)}
            </div>
          )}

          {/* Track background */}
          <div className="relative w-full h-1.5 group-hover:h-2 transition-all rounded-sm bg-white/24 overflow-hidden">
            <div
              className="absolute inset-y-0 left-0 bg-white/38"
              style={{ width: `${bufferedPct}%` }}
            />
            <div
              className="absolute inset-y-0 left-0 bg-accent"
              style={{ width: `${playedPct}%` }}
            />
          </div>

          {/* Scrubber thumb */}
          <div
            className={`absolute top-1/2 -translate-x-1/2 -translate-y-1/2 w-3 h-3 rounded-full bg-accent border border-bg transition-opacity pointer-events-none ${
              dragging ? 'opacity-100 scale-110' : 'opacity-80 group-hover:opacity-100'
            }`}
            style={{ left: `${playedPct}%` }}
          />
        </div>
      )}

      <div className="flex items-center justify-between gap-3 min-h-7 flex-wrap">
        {/* Left: Play/Pause + Skip ±10s + Timecode or LIVE + Screen controls */}
        <div className="flex items-center gap-1.5 min-w-0 flex-wrap">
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

              <button
                type="button"
                disabled={!canControl || safeDuration <= 0}
                onClick={() => onSkipRelative(-10)}
                title={t('transport.skipBack')}
                aria-label={t('transport.skipBack')}
                className="w-7 h-7 flex items-center justify-center rounded text-text-secondary hover:text-text-primary hover:bg-elevated transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed"
              >
                <RotateCcw size={13} strokeWidth={1.75} />
              </button>

              <button
                type="button"
                disabled={!canControl || safeDuration <= 0}
                onClick={() => onSkipRelative(10)}
                title={t('transport.skipForward')}
                aria-label={t('transport.skipForward')}
                className="w-7 h-7 flex items-center justify-center rounded text-text-secondary hover:text-text-primary hover:bg-elevated transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed"
              >
                <RotateCw size={13} strokeWidth={1.75} />
              </button>

              <div className="font-metric text-xs text-text-secondary flex items-center gap-1 ml-1">
                <span className="text-text-primary">{formatTimecode(displayTime)}</span>
                <span className="text-text-muted">/</span>
                <span>{formatTimecode(safeDuration)}</span>
              </div>

              {transcodeLabel && (
                <span className="font-metric text-[10px] px-1.5 py-0.5 rounded border border-border text-text-muted ml-1">
                  {t('transport.transcoding')}: {transcodeLabel}
                </span>
              )}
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

        {/* Right: Transport Switch + Local Volume + Tracks + Fullscreen */}
        <div className="flex items-center gap-2 shrink-0">
          {mode === 'cinema' && mpvAvailable && onTransportChange && (
            <div className="flex items-center p-0.5 rounded bg-bg border border-border">
              <button
                type="button"
                onClick={() => onTransportChange('mpv')}
                className={`font-metric px-1.5 py-0.5 text-[10px] rounded-sm cursor-pointer transition-colors ${
                  transport === 'mpv'
                    ? 'bg-elevated text-accent'
                    : 'text-text-muted hover:text-text-primary'
                }`}
              >
                {t('transport.transportMpv')}
              </button>
              <button
                type="button"
                onClick={() => onTransportChange('hls')}
                className={`font-metric px-1.5 py-0.5 text-[10px] rounded-sm cursor-pointer transition-colors ${
                  transport === 'hls'
                    ? 'bg-elevated text-text-primary'
                    : 'text-text-muted hover:text-text-primary'
                }`}
              >
                {t('transport.transportHls')}
              </button>
            </div>
          )}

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
              className="cc-slider w-24"
              style={{ '--slider-pct': `${Math.round(effectiveVolume * 100)}%` } as React.CSSProperties}
            />
            <span className="font-metric text-[11px] text-text-secondary w-9 text-right">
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
