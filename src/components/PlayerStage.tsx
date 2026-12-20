import { Film, FolderOpen, MonitorUp } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { RoomMode } from './TopBar';

interface PlayerStageProps {
  mode: RoomMode;
  isHost: boolean;
  onOpenFile?: () => void;
  onStartShare?: () => void;
}

export function PlayerStage({ mode, isHost, onOpenFile, onStartShare }: PlayerStageProps) {
  const { t } = useTranslation();

  return (
    <main className="relative w-full h-full bg-bg flex items-center justify-center overflow-hidden">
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
    </main>
  );
}
