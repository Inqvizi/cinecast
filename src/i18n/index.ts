import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';
import en from './locales/en.json';
import uk from './locales/uk.json';

export type SupportedLanguage = 'en' | 'uk';

const STORAGE_KEY = 'cinecast.lang';

function detectInitialLanguage(): SupportedLanguage {
  try {
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved === 'en' || saved === 'uk') {
      return saved;
    }
  } catch {
    // Ignore storage access errors in restricted webviews.
  }

  const navLang = (navigator.language || 'en').toLowerCase();
  return navLang.startsWith('uk') ? 'uk' : 'en';
}

const initialLanguage = detectInitialLanguage();

void i18n.use(initReactI18next).init({
  resources: {
    en: { translation: en },
    uk: { translation: uk },
  },
  lng: initialLanguage,
  fallbackLng: 'en',
  interpolation: {
    escapeValue: false,
  },
});

export function getCurrentLanguage(): SupportedLanguage {
  return i18n.language.startsWith('uk') ? 'uk' : 'en';
}

export async function setLanguage(lang: SupportedLanguage): Promise<void> {
  await i18n.changeLanguage(lang);
  document.documentElement.lang = lang;
  try {
    window.localStorage.setItem(STORAGE_KEY, lang);
  } catch {
    // Ignore storage write errors.
  }
}

document.documentElement.lang = initialLanguage;

export default i18n;
