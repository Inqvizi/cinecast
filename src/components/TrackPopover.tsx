import { useRef } from 'react';
import { Minus, Plus, RotateCcw, Upload } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { MediaInfo } from '../types/protocol';

interface TrackPopoverProps {
  open: boolean;
  canUpload: boolean;
  mediaInfo: MediaInfo | null;
  activeAudioTrack: number;
  activeSubtitleId: string | null;
  fontSize: 'sm' | 'md' | 'lg';
  offsetSec: number;
  onSelectAudio: (index: number) => void;
  onSelectSubtitle: (id: string | null) => void;
  onFontSizeChange: (size: 'sm' | 'md' | 'lg') => void;
  onOffsetChange: (offsetSec: number) => void;
  onUploadSrt: (file: File) => void;
}

export function TrackPopover({
  open,
  canUpload,
  mediaInfo,
  activeAudioTrack,
  activeSubtitleId,
  fontSize,
  offsetSec,
  onSelectAudio,
  onSelectSubtitle,
  onFontSizeChange,
  onOffsetChange,
  onUploadSrt,
}: TrackPopoverProps) {
  const { t } = useTranslation();
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  if (!open) return null;

  const audioTracks = mediaInfo?.audioTracks ?? [];
  const subtitles = mediaInfo?.subtitles ?? [];

  return (
    <div className="fixed bottom-16 right-3 z-40 w-[440px] max-w-[calc(100vw-24px)] rounded-md border border-border-active bg-surface p-3 grid grid-cols-2 gap-3 text-xs">
      {/* Column 1: Audio */}
      <div className="space-y-2 border-r border-border pr-3">
        <div className="text-[10px] uppercase tracking-wider font-medium text-text-muted">
          {t('tracks.audioColumn')}
        </div>
        {audioTracks.length === 0 ? (
          <p className="text-[11px] text-text-muted py-1">{t('tracks.noAudio')}</p>
        ) : (
          <div className="space-y-1 max-h-48 overflow-y-auto">
            {audioTracks.map((track) => {
              const selected = track.index === activeAudioTrack;
              return (
                <button
                  key={track.index}
                  type="button"
                  onClick={() => onSelectAudio(track.index)}
                  className={`w-full text-left px-2 py-1.5 rounded border transition-colors cursor-pointer ${
                    selected
                      ? 'border-accent bg-elevated text-text-primary'
                      : 'border-transparent hover:bg-elevated/60 text-text-secondary'
                  }`}
                >
                  <div className="truncate font-medium">{track.title}</div>
                  <div className="font-metric text-[10px] text-text-muted">
                    {track.codec.toUpperCase()} · {track.channels}ch · {track.language.toUpperCase()}
                  </div>
                </button>
              );
            })}
          </div>
        )}
      </div>

      {/* Column 2: Subtitles */}
      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-[10px] uppercase tracking-wider font-medium text-text-muted">
            {t('tracks.subtitlesColumn')}
          </span>
          {canUpload && (
            <>
              <button
                type="button"
                onClick={() => fileInputRef.current?.click()}
                className="flex items-center gap-1 px-1.5 py-0.5 rounded border border-border hover:border-border-active text-[10px] text-text-secondary hover:text-text-primary transition-colors cursor-pointer"
              >
                <Upload size={11} strokeWidth={1.75} />
                <span>{t('tracks.uploadSrt')}</span>
              </button>
              <input
                ref={fileInputRef}
                type="file"
                accept=".srt,.vtt"
                className="hidden"
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (file) onUploadSrt(file);
                  e.target.value = '';
                }}
              />
            </>
          )}
        </div>

        <div className="space-y-1 max-h-36 overflow-y-auto">
          <button
            type="button"
            onClick={() => onSelectSubtitle(null)}
            className={`w-full text-left px-2 py-1 rounded border transition-colors cursor-pointer ${
              activeSubtitleId === null
                ? 'border-accent bg-elevated text-text-primary'
                : 'border-transparent hover:bg-elevated/60 text-text-secondary'
            }`}
          >
            {t('tracks.subtitlesOff')}
          </button>
          {subtitles.map((sub) => {
            const selected = sub.id === activeSubtitleId;
            return (
              <button
                key={sub.id}
                type="button"
                onClick={() => onSelectSubtitle(sub.id)}
                className={`w-full flex items-center justify-between gap-2 px-2 py-1 rounded border transition-colors cursor-pointer ${
                  selected
                    ? 'border-accent bg-elevated text-text-primary'
                    : 'border-transparent hover:bg-elevated/60 text-text-secondary'
                }`}
              >
                <span className="truncate">{sub.title}</span>
                <span className="font-metric text-[9px] px-1 rounded border border-border text-text-muted shrink-0">
                  {sub.source === 'external'
                    ? t('tracks.externalBadge')
                    : t('tracks.embeddedBadge')}
                </span>
              </button>
            );
          })}
          {subtitles.length === 0 && (
            <p className="text-[11px] text-text-muted px-2 py-0.5">{t('tracks.noSubtitles')}</p>
          )}
        </div>

        <div className="h-px bg-border" />

        {/* Font size */}
        <div className="flex items-center justify-between">
          <span className="text-[11px] text-text-secondary">{t('tracks.fontSize')}</span>
          <div className="flex items-center gap-0.5 bg-bg border border-border rounded p-0.5">
            {(['sm', 'md', 'lg'] as const).map((sz) => (
              <button
                key={sz}
                type="button"
                onClick={() => onFontSizeChange(sz)}
                className={`font-metric px-2 py-0.5 text-[10px] uppercase rounded-sm cursor-pointer ${
                  fontSize === sz
                    ? 'bg-elevated text-text-primary'
                    : 'text-text-muted hover:text-text-primary'
                }`}
              >
                {sz}
              </button>
            ))}
          </div>
        </div>

        {/* Timing offset ±0.5s */}
        <div className="flex items-center justify-between">
          <span className="text-[11px] text-text-secondary">{t('tracks.offset')}</span>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => onOffsetChange(Math.round((offsetSec - 0.5) * 10) / 10)}
              aria-label="-0.5s"
              className="w-6 h-6 flex items-center justify-center rounded border border-border hover:border-border-active text-text-secondary hover:text-text-primary cursor-pointer"
            >
              <Minus size={11} strokeWidth={1.75} />
            </button>
            <span className="font-metric text-[11px] text-text-primary w-12 text-center">
              {offsetSec >= 0 ? '+' : ''}
              {offsetSec.toFixed(1)}s
            </span>
            <button
              type="button"
              onClick={() => onOffsetChange(Math.round((offsetSec + 0.5) * 10) / 10)}
              aria-label="+0.5s"
              className="w-6 h-6 flex items-center justify-center rounded border border-border hover:border-border-active text-text-secondary hover:text-text-primary cursor-pointer"
            >
              <Plus size={11} strokeWidth={1.75} />
            </button>
            <button
              type="button"
              onClick={() => onOffsetChange(0)}
              title={t('tracks.resetOffset')}
              className="w-6 h-6 flex items-center justify-center rounded border border-border hover:border-border-active text-text-muted hover:text-text-primary cursor-pointer"
            >
              <RotateCcw size={11} strokeWidth={1.75} />
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
