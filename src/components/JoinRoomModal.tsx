import { type FormEvent, useState } from 'react';
import { LogIn, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { parseRemoteRoomUrl } from '../lib/env';

interface JoinRoomModalProps {
  open: boolean;
  onClose: () => void;
  onJoin: (params: { baseUrl: string; key?: string; pin?: string; displayName: string }) => void;
}

export function JoinRoomModal({ open, onClose, onJoin }: JoinRoomModalProps) {
  const { t } = useTranslation();
  const [urlInput, setUrlInput] = useState('');
  const [pin, setPin] = useState('');
  const [name, setName] = useState(() => {
    try {
      return window.localStorage.getItem('cinecast.name') ?? '';
    } catch {
      return '';
    }
  });
  const [error, setError] = useState<string | null>(null);

  if (!open) return null;

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    const parsed = parseRemoteRoomUrl(urlInput);
    if (!parsed) {
      setError(t('join.invalidUrl'));
      return;
    }
    const cleanPin = pin.replace(/\D/g, '').slice(0, 4);
    if (!parsed.key && cleanPin.length !== 4) {
      setError(t('join.keyOrPinRequired'));
      return;
    }

    const displayName = name.trim() || t('auth.namePlaceholder');
    try {
      window.localStorage.setItem('cinecast.name', displayName);
    } catch {
      // ignore storage errors
    }

    setError(null);
    onJoin({
      baseUrl: parsed.baseUrl,
      key: parsed.key,
      pin: cleanPin.length === 4 ? cleanPin : undefined,
      displayName,
    });
  };

  return (
    <div className="fixed inset-0 z-50 bg-bg/85 flex items-center justify-center p-4">
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-sm rounded-md border border-border-active bg-surface p-5 space-y-4 text-xs"
      >
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <div className="w-7 h-7 rounded bg-elevated border border-border flex items-center justify-center text-accent">
              <LogIn size={14} strokeWidth={1.75} />
            </div>
            <h2 className="text-sm font-medium text-text-primary">{t('join.title')}</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t('join.cancel')}
            className="w-7 h-7 flex items-center justify-center rounded text-text-muted hover:text-text-primary hover:bg-elevated cursor-pointer"
          >
            <X size={14} strokeWidth={1.75} />
          </button>
        </div>

        <p className="text-xs leading-relaxed text-text-secondary">{t('join.subtitle')}</p>

        <div className="space-y-3">
          <div className="space-y-1">
            <label htmlFor="cc-join-url" className="block text-[11px] text-text-secondary">
              {t('join.urlLabel')}
            </label>
            <input
              id="cc-join-url"
              type="text"
              autoFocus
              value={urlInput}
              onChange={(e) => {
                setUrlInput(e.target.value);
                setError(null);
              }}
              placeholder={t('join.urlPlaceholder')}
              className="font-metric w-full h-9 px-2.5 text-[11px] rounded border border-border bg-bg text-text-primary focus:outline-none focus:border-accent"
            />
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <div className="space-y-1">
              <label htmlFor="cc-join-pin" className="block text-[11px] text-text-secondary">
                {t('join.pinOptional')}
              </label>
              <input
                id="cc-join-pin"
                type="text"
                inputMode="numeric"
                maxLength={4}
                value={pin}
                onChange={(e) => {
                  setPin(e.target.value.replace(/\D/g, '').slice(0, 4));
                  setError(null);
                }}
                placeholder={t('auth.pinPlaceholder')}
                className="font-metric w-full h-8 px-2.5 text-center tracking-[0.25em] rounded border border-border bg-bg text-text-primary focus:outline-none focus:border-accent"
              />
            </div>

            <div className="space-y-1">
              <label htmlFor="cc-join-name" className="block text-[11px] text-text-secondary">
                {t('auth.nameLabel')}
              </label>
              <input
                id="cc-join-name"
                type="text"
                maxLength={24}
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder={t('auth.namePlaceholder')}
                className="w-full h-8 px-2.5 rounded border border-border bg-bg text-text-primary focus:outline-none focus:border-accent"
              />
            </div>
          </div>
        </div>

        {error && <p className="text-xs text-status-error">{error}</p>}

        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onClose}
            className="h-8 px-3 rounded border border-border hover:border-border-active text-text-secondary hover:text-text-primary cursor-pointer"
          >
            {t('join.cancel')}
          </button>
          <button
            type="submit"
            className="h-8 px-3.5 rounded font-medium bg-accent text-[#0B0C0E] hover:bg-accent-hover transition-colors cursor-pointer"
          >
            {t('auth.joinAction')}
          </button>
        </div>
      </form>
    </div>
  );
}
