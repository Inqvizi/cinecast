import { type FormEvent, useState } from 'react';
import { Clock, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';

interface GoToTimeModalProps {
  open: boolean;
  duration: number;
  onClose: () => void;
  onJump: (seconds: number) => void;
}

/**
 * Parses `HH:MM:SS`, `MM:SS`, or raw seconds into a numeric second offset.
 */
export function parseTimeInput(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  if (/^\d+(\.\d+)?$/.test(trimmed)) {
    const val = Number(trimmed);
    return Number.isFinite(val) && val >= 0 ? val : null;
  }

  const parts = trimmed.split(':').map((p) => p.trim());
  if (parts.length < 2 || parts.length > 3 || parts.some((p) => !/^\d+$/.test(p))) {
    return null;
  }

  if (parts.length === 2) {
    const [m, s] = parts.map(Number);
    return m * 60 + s;
  }

  const [h, m, s] = parts.map(Number);
  return h * 3600 + m * 60 + s;
}

export function GoToTimeModal({ open, duration, onClose, onJump }: GoToTimeModalProps) {
  const { t } = useTranslation();
  const [value, setValue] = useState('');
  const [error, setError] = useState(false);

  if (!open) return null;

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    const parsed = parseTimeInput(value);
    if (parsed === null) {
      setError(true);
      return;
    }
    const target = duration > 0 ? Math.min(duration, parsed) : parsed;
    setError(false);
    setValue('');
    onJump(target);
    onClose();
  };

  return (
    <div className="fixed inset-0 z-50 bg-bg/85 flex items-center justify-center p-4">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-xs rounded-md border border-border-active bg-surface p-4 space-y-3 text-xs"
      >
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Clock size={14} strokeWidth={1.75} className="text-accent" />
            <h2 className="text-sm font-medium text-text-primary">{t('goTo.title')}</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t('goTo.cancel')}
            className="w-6 h-6 flex items-center justify-center rounded text-text-muted hover:text-text-primary hover:bg-elevated cursor-pointer"
          >
            <X size={13} strokeWidth={1.75} />
          </button>
        </div>

        <input
          type="text"
          autoFocus
          value={value}
          onChange={(e) => {
            setValue(e.target.value);
            setError(false);
          }}
          placeholder={t('goTo.placeholder')}
          className="font-metric w-full h-9 px-3 text-sm text-center rounded border border-border bg-bg text-text-primary focus:outline-none focus:border-accent"
        />

        {error && <p className="text-[11px] text-status-error">{t('goTo.invalid')}</p>}

        <div className="flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="h-8 px-3 rounded border border-border hover:border-border-active text-text-secondary hover:text-text-primary cursor-pointer"
          >
            {t('goTo.cancel')}
          </button>
          <button
            type="submit"
            className="h-8 px-3.5 rounded font-medium bg-accent text-[#0B0C0E] hover:bg-accent-hover cursor-pointer"
          >
            {t('goTo.submit')}
          </button>
        </div>
      </form>
    </div>
  );
}
