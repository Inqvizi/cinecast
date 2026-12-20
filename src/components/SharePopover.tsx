import { Check, Copy, Globe, Lock, Users } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { TunnelStatus } from '../types/protocol';

interface SharePopoverProps {
  open: boolean;
  roomPin: string | null;
  roomKey: string | null;
  lanUrls: string[];
  tunnelStatus: TunnelStatus;
  hostOnlyControl: boolean;
  onStartTunnel: () => void;
  onStopTunnel: () => void;
  onToggleHostOnly: (hostOnly: boolean) => void;
  onNotify: (message: string) => void;
}

export function SharePopover({
  open,
  roomPin,
  roomKey,
  lanUrls,
  tunnelStatus,
  hostOnlyControl,
  onStartTunnel,
  onStopTunnel,
  onToggleHostOnly,
  onNotify,
}: SharePopoverProps) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);

  if (!open) return null;

  const publicUrl =
    tunnelStatus.state === 'active' && roomKey
      ? `${tunnelStatus.url}/?key=${roomKey}`
      : tunnelStatus.state === 'active'
        ? tunnelStatus.url
        : null;
  const shareUrl = publicUrl ?? lanUrls[0] ?? window.location.href;

  const copyText = async (value: string) => {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      onNotify(t('topbar.linkCopied'));
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Ignore clipboard failures in restricted contexts.
    }
  };

  return (
    <div className="fixed top-12 right-3 z-40 w-80 rounded-md border border-border-active bg-surface p-3 space-y-3 text-xs">
      {/* Share URL */}
      <div className="space-y-1.5">
        <div className="flex items-center justify-between text-[10px] uppercase tracking-wider text-text-muted">
          <span>{tunnelStatus.state === 'active' ? t('tunnel.active') : t('topbar.copyLink')}</span>
          {roomPin && (
            <button
              type="button"
              onClick={() => void copyText(roomPin)}
              className="font-metric text-[11px] text-text-secondary hover:text-text-primary cursor-pointer"
            >
              {t('topbar.pinLabel')} {roomPin}
            </button>
          )}
        </div>
        <div className="flex items-center gap-1.5">
          <input
            type="text"
            readOnly
            value={shareUrl}
            className="font-metric flex-1 h-8 px-2 text-[11px] rounded border border-border bg-bg text-text-secondary focus:outline-none"
          />
          <button
            type="button"
            onClick={() => void copyText(shareUrl)}
            className="h-8 px-2.5 flex items-center gap-1 rounded bg-accent text-[#0B0C0E] hover:bg-accent-hover font-medium transition-colors cursor-pointer shrink-0"
          >
            {copied ? <Check size={13} strokeWidth={2} /> : <Copy size={13} strokeWidth={1.75} />}
            <span>{t('topbar.copyLink')}</span>
          </button>
        </div>
      </div>

      <div className="h-px bg-border" />

      {/* Control Policy */}
      <div className="flex items-center justify-between gap-2">
        <span className="text-text-secondary">
          {hostOnlyControl ? t('topbar.hostOnly') : t('topbar.everyoneControl')}
        </span>
        <div className="flex items-center p-0.5 rounded bg-bg border border-border">
          <button
            type="button"
            onClick={() => onToggleHostOnly(false)}
            className={`flex items-center gap-1 px-2 py-1 text-[11px] rounded-sm cursor-pointer ${
              !hostOnlyControl ? 'bg-elevated text-text-primary' : 'text-text-muted'
            }`}
          >
            <Users size={11} strokeWidth={1.75} />
            <span>{t('topbar.everyoneControl')}</span>
          </button>
          <button
            type="button"
            onClick={() => onToggleHostOnly(true)}
            className={`flex items-center gap-1 px-2 py-1 text-[11px] rounded-sm cursor-pointer ${
              hostOnlyControl ? 'bg-elevated text-text-primary' : 'text-text-muted'
            }`}
          >
            <Lock size={11} strokeWidth={1.75} />
            <span>{t('topbar.hostOnly')}</span>
          </button>
        </div>
      </div>

      <div className="h-px bg-border" />

      {/* Cloudflare Tunnel */}
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0">
          <Globe
            size={13}
            strokeWidth={1.75}
            className={tunnelStatus.state === 'active' ? 'text-status-ok' : 'text-text-muted'}
          />
          <span className="truncate text-[11px] text-text-secondary">
            {tunnelStatus.state === 'starting'
              ? t('tunnel.starting')
              : tunnelStatus.state === 'active'
                ? t('tunnel.active')
                : tunnelStatus.state === 'error'
                  ? tunnelStatus.message
                  : t('tunnel.start')}
          </span>
        </div>

        <button
          type="button"
          onClick={tunnelStatus.state === 'stopped' || tunnelStatus.state === 'error' ? onStartTunnel : onStopTunnel}
          className={`px-2.5 py-1 rounded text-[11px] font-medium border transition-colors cursor-pointer shrink-0 ${
            tunnelStatus.state === 'active' || tunnelStatus.state === 'starting'
              ? 'border-status-error/40 text-status-error hover:bg-status-error/10'
              : 'border-border hover:border-border-active text-text-primary hover:bg-elevated'
          }`}
        >
          {tunnelStatus.state === 'stopped' || tunnelStatus.state === 'error'
            ? t('tunnel.start')
            : t('tunnel.stop')}
        </button>
      </div>
    </div>
  );
}
