import { Activity, Download, Film, FolderOpen, Link2, LogIn, LogOut, MonitorUp } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { getCurrentLanguage, setLanguage } from '../i18n';
import type { RoomMode } from '../types/protocol';

export type { RoomMode };

interface TopBarProps {
  mode: RoomMode;
  onModeChange: (mode: RoomMode) => void;
  serverOnline: boolean;
  isHost: boolean;
  mediaTitle: string | null;
  roomPin: string | null;
  tunnelActive: boolean;
  hudVisible: boolean;
  shareOpen: boolean;
  isRemoteViewer: boolean;
  downloadAppUrl?: string | null;
  updateVersion?: string | null;
  updateInstalling?: boolean;
  onInstallUpdate?: () => void;
  onToggleHud: () => void;
  onToggleShare: () => void;
  onJoinRoom?: () => void;
  onLeaveRoom?: () => void;
  onOpenFile?: () => void;
  visible: boolean;
}

export function TopBar({
  mode,
  onModeChange,
  serverOnline,
  isHost,
  mediaTitle,
  roomPin,
  tunnelActive,
  hudVisible,
  shareOpen,
  isRemoteViewer,
  downloadAppUrl,
  updateVersion,
  updateInstalling,
  onInstallUpdate,
  onToggleHud,
  onToggleShare,
  onJoinRoom,
  onLeaveRoom,
  onOpenFile,
  visible,
}: TopBarProps) {
  const { t } = useTranslation();
  const lang = getCurrentLanguage();

  const handleToggleLang = () => {
    void setLanguage(lang === 'en' ? 'uk' : 'en');
  };

  return (
    <header
      className={`fixed inset-x-0 top-0 z-30 h-11 px-3 flex items-center justify-between gap-2 border-b border-border bg-surface/94 transition-opacity duration-200 ${
        visible ? 'opacity-100' : 'opacity-0 pointer-events-none'
      }`}
    >
      {/* Left: Brand + Mode Switch + Media Title */}
      <div className="flex items-center gap-2.5 min-w-0">
        <div className="flex items-center gap-2 shrink-0">
          <span
            className="inline-block w-2 h-2 rounded-full shrink-0"
            style={{
              backgroundColor: serverOnline ? 'var(--color-status-ok)' : 'var(--color-status-warn)',
            }}
            title={serverOnline ? t('topbar.serverOnline') : t('topbar.serverOffline')}
          />
          <span className="text-[13px] font-semibold tracking-tight text-text-primary">
            {t('app.name')}
          </span>
          <span className="text-[10px] uppercase tracking-wider px-1.5 py-0.5 rounded border border-border text-text-secondary">
            {isHost ? t('app.roleHost') : t('app.roleViewer')}
          </span>
        </div>

        <div className="h-4 w-px bg-border shrink-0" />

        <div
          className="flex items-center p-0.5 rounded bg-bg border border-border shrink-0"
          role="tablist"
        >
          <button
            type="button"
            role="tab"
            disabled={!isHost}
            aria-selected={mode === 'cinema'}
            onClick={() => onModeChange('cinema')}
            className={`flex items-center gap-1.5 px-2.5 py-1 text-xs font-medium rounded-sm transition-colors cursor-pointer disabled:cursor-not-allowed disabled:opacity-60 ${
              mode === 'cinema'
                ? 'bg-elevated text-text-primary'
                : 'text-text-secondary hover:text-text-primary'
            }`}
          >
            <Film size={13} strokeWidth={1.75} />
            <span>{t('mode.cinema')}</span>
          </button>
          <button
            type="button"
            role="tab"
            disabled={!isHost}
            aria-selected={mode === 'screen'}
            onClick={() => onModeChange('screen')}
            className={`flex items-center gap-1.5 px-2.5 py-1 text-xs font-medium rounded-sm transition-colors cursor-pointer disabled:cursor-not-allowed disabled:opacity-60 ${
              mode === 'screen'
                ? 'bg-elevated text-text-primary'
                : 'text-text-secondary hover:text-text-primary'
            }`}
          >
            <MonitorUp size={13} strokeWidth={1.75} />
            <span>{t('mode.screen')}</span>
          </button>
        </div>

        {isHost && mode === 'cinema' && onOpenFile && (
          <button
            type="button"
            onClick={onOpenFile}
            className="hidden sm:flex items-center gap-1.5 px-2 py-1 text-xs text-text-secondary hover:text-text-primary border border-border hover:border-border-active rounded transition-colors cursor-pointer shrink-0"
          >
            <FolderOpen size={13} strokeWidth={1.75} />
            <span>{t('topbar.openFile')}</span>
          </button>
        )}

        {mode === 'cinema' && mediaTitle && (
          <span className="hidden md:block truncate text-xs text-text-secondary max-w-[260px]">
            {mediaTitle}
          </span>
        )}
      </div>

      {/* Right: Update, Download, Join/Leave, Share/PIN, HUD, Language */}
      <div className="flex items-center gap-1.5 shrink-0">
        {updateVersion && onInstallUpdate && (
          <button
            type="button"
            disabled={updateInstalling}
            onClick={onInstallUpdate}
            className="flex items-center gap-1.5 px-2 py-1 text-xs rounded border border-accent text-accent bg-elevated hover:bg-accent hover:text-[#0B0C0E] transition-colors cursor-pointer disabled:opacity-60"
          >
            <Download size={13} strokeWidth={1.75} />
            <span>
              {updateInstalling
                ? t('updater.installing')
                : t('updater.available', { version: updateVersion })}
            </span>
          </button>
        )}

        {!isHost && downloadAppUrl && (
          <a
            href={downloadAppUrl}
            download="CineCast-Setup.exe"
            className="flex items-center gap-1.5 px-2 py-1 text-xs rounded border border-border text-text-secondary hover:text-text-primary hover:border-border-active transition-colors"
          >
            <Download size={13} strokeWidth={1.75} />
            <span className="hidden sm:inline">{t('topbar.downloadApp')}</span>
          </a>
        )}

        {isRemoteViewer && onLeaveRoom && (
          <button
            type="button"
            onClick={onLeaveRoom}
            className="flex items-center gap-1.5 px-2 py-1 text-xs rounded border border-status-error/40 text-status-error hover:bg-status-error/10 transition-colors cursor-pointer"
          >
            <LogOut size={13} strokeWidth={1.75} />
            <span className="hidden sm:inline">{t('topbar.leaveRoom')}</span>
          </button>
        )}

        {isHost && !isRemoteViewer && onJoinRoom && (
          <button
            type="button"
            onClick={onJoinRoom}
            className="flex items-center gap-1.5 px-2 py-1 text-xs rounded border border-border text-text-secondary hover:text-text-primary hover:border-border-active transition-colors cursor-pointer"
          >
            <LogIn size={13} strokeWidth={1.75} />
            <span className="hidden sm:inline">{t('topbar.joinRoom')}</span>
          </button>
        )}

        {isHost && !isRemoteViewer && (
          <button
            type="button"
            onClick={onToggleShare}
            className={`flex items-center gap-1.5 px-2 py-1 text-xs rounded border transition-colors cursor-pointer ${
              shareOpen || tunnelActive
                ? 'border-accent text-accent bg-elevated'
                : 'border-border text-text-secondary hover:text-text-primary hover:border-border-active'
            }`}
          >
            <Link2 size={13} strokeWidth={1.75} />
            <span className="hidden sm:inline">{t('topbar.copyLink')}</span>
            {roomPin && (
              <span className="font-metric text-[11px] text-text-primary ml-0.5">{roomPin}</span>
            )}
          </button>
        )}

        <button
          type="button"
          onClick={onToggleHud}
          title={t('topbar.hudTooltip')}
          aria-pressed={hudVisible}
          className={`flex items-center gap-1.5 px-2 py-1 text-xs rounded border transition-colors cursor-pointer ${
            hudVisible
              ? 'border-accent text-accent bg-elevated'
              : 'border-border text-text-secondary hover:text-text-primary hover:border-border-active'
          }`}
        >
          <Activity size={13} strokeWidth={1.75} />
          <span>{t('topbar.hud')}</span>
        </button>

        <button
          type="button"
          onClick={handleToggleLang}
          title={t('topbar.languageToggle')}
          className="font-metric px-2 py-1 text-[11px] font-medium rounded border border-border text-text-secondary hover:text-text-primary hover:border-border-active transition-colors cursor-pointer"
        >
          {lang === 'en' ? 'EN / UA' : 'UA / EN'}
        </button>
      </div>
    </header>
  );
}
