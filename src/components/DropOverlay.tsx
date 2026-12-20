import { Upload } from 'lucide-react';
import { useTranslation } from 'react-i18next';

interface DropOverlayProps {
  visible: boolean;
}

export function DropOverlay({ visible }: DropOverlayProps) {
  const { t } = useTranslation();

  if (!visible) return null;

  return (
    <div className="fixed inset-0 z-50 bg-bg/85 flex items-center justify-center p-6 pointer-events-none">
      <div className="w-full max-w-md rounded-md border border-dashed border-accent bg-surface p-8 flex flex-col items-center text-center gap-3">
        <Upload size={24} strokeWidth={1.75} className="text-accent" />
        <p className="text-sm font-medium text-text-primary">{t('stage.dropOverlayTitle')}</p>
        <p className="text-xs text-text-secondary">{t('stage.dropOverlayHint')}</p>
      </div>
    </div>
  );
}
