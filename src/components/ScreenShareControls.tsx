import { MonitorOff, MonitorUp } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { ContentHint, ScreenResolution } from '../lib/webrtcMesh';

interface ScreenShareControlsProps {
  isSharing: boolean;
  resolution: ScreenResolution;
  contentHint: ContentHint;
  maxBitrateMbps: number;
  onResolutionChange: (res: ScreenResolution) => void;
  onContentHintChange: (hint: ContentHint) => void;
  onBitrateChange: (mbps: number) => void;
  onStart: () => void;
  onStop: () => void;
}

export function ScreenShareControls({
  isSharing,
  resolution,
  contentHint,
  maxBitrateMbps,
  onResolutionChange,
  onContentHintChange,
  onBitrateChange,
  onStart,
  onStop,
}: ScreenShareControlsProps) {
  const { t } = useTranslation();

  return (
    <div className="flex flex-wrap items-center gap-3 text-xs">
      {/* Resolution */}
      <div className="flex items-center gap-1 bg-bg border border-border rounded p-0.5">
        {(['1080p', '1440p'] as ScreenResolution[]).map((res) => (
          <button
            key={res}
            type="button"
            disabled={isSharing}
            onClick={() => onResolutionChange(res)}
            className={`font-metric px-2 py-0.5 text-[11px] rounded-sm transition-colors cursor-pointer disabled:cursor-not-allowed ${
              resolution === res
                ? 'bg-elevated text-text-primary'
                : 'text-text-secondary hover:text-text-primary'
            }`}
          >
            {res}
          </button>
        ))}
      </div>

      {/* Content hint */}
      <div className="flex items-center gap-1 bg-bg border border-border rounded p-0.5">
        <button
          type="button"
          onClick={() => onContentHintChange('motion')}
          className={`px-2 py-0.5 text-[11px] rounded-sm transition-colors cursor-pointer ${
            contentHint === 'motion'
              ? 'bg-elevated text-text-primary'
              : 'text-text-secondary hover:text-text-primary'
          }`}
        >
          {t('screen.hintMotion')}
        </button>
        <button
          type="button"
          onClick={() => onContentHintChange('detail')}
          className={`px-2 py-0.5 text-[11px] rounded-sm transition-colors cursor-pointer ${
            contentHint === 'detail'
              ? 'bg-elevated text-text-primary'
              : 'text-text-secondary hover:text-text-primary'
          }`}
        >
          {t('screen.hintDetail')}
        </button>
      </div>

      {/* Bitrate 2-12 Mbps */}
      <div className="flex items-center gap-1.5">
        <input
          type="range"
          min={2}
          max={12}
          step={0.5}
          value={maxBitrateMbps}
          onChange={(e) => onBitrateChange(Number(e.target.value))}
          aria-label={t('screen.bitrate')}
          className="cc-slider w-24"
          style={
            {
              '--slider-pct': `${Math.round(((maxBitrateMbps - 2) / 10) * 100)}%`,
            } as React.CSSProperties
          }
        />
        <span className="font-metric text-[11px] text-text-secondary w-16">
          {maxBitrateMbps.toFixed(1)} Mbps
        </span>
      </div>

      {/* Start / Stop */}
      <button
        type="button"
        onClick={isSharing ? onStop : onStart}
        className={`flex items-center gap-1.5 px-2.5 py-1 rounded text-xs font-medium transition-colors cursor-pointer ${
          isSharing
            ? 'bg-status-error/15 border border-status-error/40 text-status-error hover:bg-status-error/25'
            : 'bg-accent text-[#0B0C0E] hover:bg-accent-hover'
        }`}
      >
        {isSharing ? (
          <>
            <MonitorOff size={13} strokeWidth={1.75} />
            <span>{t('stage.stopShareAction')}</span>
          </>
        ) : (
          <>
            <MonitorUp size={13} strokeWidth={1.75} />
            <span>{t('stage.startShareAction')}</span>
          </>
        )}
      </button>
    </div>
  );
}
