import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';
import { deDE } from './locales/de-DE';
import { enUS } from './locales/en-US';
import { esES } from './locales/es-ES';
import { frFR } from './locales/fr-FR';
import { jaJP } from './locales/ja-JP';
import { koKR } from './locales/ko-KR';
import { ruRU } from './locales/ru-RU';
import { zhCN, type TranslationDict, type TranslationKey } from './locales/zh-CN';
import { zhTW } from './locales/zh-TW';
import {
  SUPPORTED_LOCALES,
  formatMessage,
  localizeModField,
  localizeModSchema,
  normalizeLanguageSetting,
  resolveLocale,
  type LanguageSetting,
  type LocaleCode,
} from './types';

export {
  SUPPORTED_LOCALES,
  formatMessage,
  localizeModField,
  localizeModSchema,
  normalizeLanguageSetting,
  resolveLocale,
  type LanguageSetting,
  type LocaleCode,
  type TranslationKey,
};

const STORAGE_KEY = 'spindle.language';

const DICTS: Record<LocaleCode, TranslationDict> = {
  'zh-CN': zhCN,
  'zh-TW': zhTW,
  'en-US': enUS,
  'ja-JP': jaJP,
  'ko-KR': koKR,
  'fr-FR': frFR,
  'de-DE': deDE,
  'es-ES': esES,
  'ru-RU': ruRU,
};

function readInitialSetting(): LanguageSetting {
  try {
    return normalizeLanguageSetting(window.localStorage.getItem(STORAGE_KEY));
  } catch {
    return 'auto';
  }
}

let activeGlobalLocale: LocaleCode = resolveLocale(
  typeof window !== 'undefined' ? readInitialSetting() : 'zh-CN',
);

export function tGlobal(
  key: TranslationKey,
  params?: Record<string, string | number>,
): string {
  const dict = DICTS[activeGlobalLocale] ?? zhCN;
  return formatMessage(dict[key] ?? zhCN[key] ?? key, params);
}

interface I18nContextValue {
  setting: LanguageSetting;
  locale: LocaleCode;
  setSetting: (next: LanguageSetting) => void;
  t: (key: TranslationKey, params?: Record<string, string | number>) => string;
}

const I18nContext = createContext<I18nContextValue>({
  setting: 'auto',
  locale: 'zh-CN',
  setSetting: () => {},
  t: tGlobal,
});

export function I18nProvider({ children }: { children: ReactNode }) {
  const [setting, setSettingState] = useState<LanguageSetting>(readInitialSetting);
  const locale = useMemo(() => resolveLocale(setting), [setting]);

  useEffect(() => {
    activeGlobalLocale = locale;
    if (typeof document !== 'undefined') {
      document.documentElement.lang = locale;
    }
  }, [locale]);

  const setSetting = useCallback((next: LanguageSetting) => {
    const norm = normalizeLanguageSetting(next);
    setSettingState(norm);
    try {
      window.localStorage.setItem(STORAGE_KEY, norm);
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }, []);

  const t = useCallback(
    (key: TranslationKey, params?: Record<string, string | number>) => {
      const dict = DICTS[locale] ?? zhCN;
      return formatMessage(dict[key] ?? zhCN[key] ?? key, params);
    },
    [locale],
  );

  const value = useMemo(
    () => ({ setting, locale, setSetting, t }),
    [setting, locale, setSetting, t],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n() {
  return useContext(I18nContext);
}
