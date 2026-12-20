import { useTranslation } from 'react-i18next';
import type { Participant, StreamTelemetry, SyncStatus } from '../types/protocol';

interface CornerHudProps {
  visible: boolean;
  participants: Participant[];
  telemetry: StreamTelemetry | null;
  localDriftMs: number | null;
  localPingMs: number | null;
  localStatus: SyncStatus;
  serverPort: number;
}

function statusColor(status: SyncStatus): string {
  switch (status) {
    case 'synced':
      return 'var(--color-status-ok)';
    case 'soft_sync':
    case 'buffering':
      return 'var(--color-status-warn)';
    case 'drift':
      return 'var(--color-status-error)';
  }
}

export function CornerHud({
  visible,
  participants,
  telemetry,
  localDriftMs,
  localPingMs,
  localStatus,
  serverPort,
}: CornerHudProps) {
  const { t } = useTranslation();

  if (!visible) return null;

  const statusLabel = (status: SyncStatus) => {
    switch (status) {
      case 'synced':
        return t('hud.statusSynced');
      case 'soft_sync':
        return t('hud.statusSoftSync');
      case 'buffering':
        return t('hud.statusBuffering');
      case 'drift':
        return t('hud.statusDrift');
    }
  };

  return (
    <aside className="fixed top-14 right-3 z-20 w-72 rounded-md border border-border bg-surface/94 p-3 space-y-2.5 text-xs">
      <div className="flex items-center justify-between">
        <span className="text-[11px] uppercase tracking-wider font-medium text-text-secondary">
          {t('hud.title')}
        </span>
        <span className="font-metric text-[11px] text-text-muted">:{serverPort}</span>
      </div>

      {/* Live stream telemetry */}
      <div className="rounded border border-border bg-bg px-2.5 py-2 space-y-1">
        <div className="flex items-center justify-between text-[10px] uppercase tracking-wider text-text-muted">
          <span>{t('hud.stream')}</span>
          <span>{statusLabel(localStatus)}</span>
        </div>
        {telemetry ? (
          <div className="font-metric text-[12px] text-text-primary">
            {telemetry.height}p · {Math.round(telemetry.fps)}fps · {telemetry.bitrateMbps.toFixed(1)}{' '}
            Mbps
          </div>
        ) : (
          <div className="text-[11px] text-text-muted">{t('hud.emptyStream')}</div>
        )}
        <div className="flex items-center justify-between pt-0.5 font-metric text-[11px] text-text-secondary">
          <span>
            {t('hud.ping')}: {localPingMs !== null ? `${localPingMs} ms` : '—'}
          </span>
          <span>
            {t('hud.drift')}:{' '}
            {localDriftMs !== null ? `${localDriftMs >= 0 ? '+' : ''}${localDriftMs} ms` : '—'}
          </span>
        </div>
      </div>

      {/* Participants */}
      <div className="space-y-1.5">
        <div className="flex items-center justify-between text-[10px] uppercase tracking-wider text-text-muted">
          <span>{t('hud.participants')}</span>
          <span className="font-metric">{participants.length}</span>
        </div>
        <div className="max-h-40 overflow-y-auto space-y-1">
          {participants.map((p) => (
            <div
              key={p.id}
              className="flex items-center justify-between gap-2 px-2 py-1 rounded bg-bg/70 border border-border"
            >
              <div className="flex items-center gap-1.5 min-w-0">
                <span
                  className="inline-block w-1.5 h-1.5 rounded-full shrink-0"
                  style={{ backgroundColor: statusColor(p.syncStatus) }}
                  title={statusLabel(p.syncStatus)}
                />
                <span className="truncate text-text-primary">{p.displayName}</span>
                {p.role === 'host' && (
                  <span className="text-[9px] uppercase tracking-wider px-1 rounded border border-border text-accent shrink-0">
                    {t('app.roleHost')}
                  </span>
                )}
              </div>
              <span className="font-metric text-[11px] text-text-muted shrink-0">
                {p.pingMs !== null ? `${p.pingMs}ms` : '—'}
              </span>
            </div>
          ))}
        </div>
      </div>
    </aside>
  );
}
