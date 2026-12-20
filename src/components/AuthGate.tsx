import { type FormEvent, useState } from 'react';
import { KeyRound } from 'lucide-react';
import { useTranslation } from 'react-i18next';

interface AuthGateProps {
  error: string | null;
  onSubmit: (pin: string, displayName: string) => void;
}

export function AuthGate({ error, onSubmit }: AuthGateProps) {
  const { t } = useTranslation();
  const [pin, setPin] = useState('');
  const [name, setName] = useState(() => {
    try {
      return window.localStorage.getItem('cinecast.name') ?? '';
    } catch {
      return '';
    }
  });

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    const cleanPin = pin.replace(/\D/g, '').slice(0, 4);
    if (cleanPin.length !== 4) return;
    const cleanName = name.trim() || t('auth.namePlaceholder');
    try {
      window.localStorage.setItem('cinecast.name', cleanName);
    } catch {
      // ignore storage errors
    }
    onSubmit(cleanPin, cleanName);
  };

  return (
    <div className="fixed inset-0 z-50 bg-bg flex items-center justify-center p-4">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-xs rounded-md border border-border bg-surface p-5 space-y-4"
      >
        <div className="flex items-center gap-2.5">
          <div className="w-8 h-8 rounded bg-elevated border border-border flex items-center justify-center text-accent">
            <KeyRound size={15} strokeWidth={1.75} />
          </div>
          <div>
            <h1 className="text-sm font-medium text-text-primary">{t('auth.title')}</h1>
            <p className="text-[11px] text-text-muted">{t('app.name')}</p>
          </div>
        </div>

        <p className="text-xs leading-relaxed text-text-secondary">{t('auth.subtitle')}</p>

        <div className="space-y-2.5">
          <div className="space-y-1">
            <label htmlFor="cc-pin" className="block text-[11px] text-text-secondary">
              {t('topbar.pinLabel')}
            </label>
            <input
              id="cc-pin"
              type="text"
              inputMode="numeric"
              maxLength={4}
              autoFocus
              value={pin}
              onChange={(e) => setPin(e.target.value.replace(/\D/g, '').slice(0, 4))}
              placeholder={t('auth.pinPlaceholder')}
              className="font-metric w-full h-10 px-3 text-center text-lg tracking-[0.4em] rounded border border-border bg-bg text-text-primary focus:outline-none focus:border-accent"
            />
          </div>

          <div className="space-y-1">
            <label htmlFor="cc-name" className="block text-[11px] text-text-secondary">
              {t('auth.nameLabel')}
            </label>
            <input
              id="cc-name"
              type="text"
              maxLength={24}
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t('auth.namePlaceholder')}
              className="w-full h-8 px-2.5 text-xs rounded border border-border bg-bg text-text-primary focus:outline-none focus:border-accent"
            />
          </div>
        </div>

        {error && <p className="text-xs text-status-error">{t('auth.invalidPin')}</p>}

        <button
          type="submit"
          disabled={pin.length !== 4}
          className="w-full h-9 rounded text-xs font-medium bg-accent text-[#0B0C0E] hover:bg-accent-hover disabled:opacity-40 disabled:cursor-not-allowed transition-colors cursor-pointer"
        >
          {t('auth.joinAction')}
        </button>
      </form>
    </div>
  );
}
