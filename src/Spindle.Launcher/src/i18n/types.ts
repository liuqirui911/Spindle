import type { ModUiField, ModUiSchema } from '../types';

export type LocaleCode =
  | 'zh-CN'
  | 'zh-TW'
  | 'en-US'
  | 'ja-JP'
  | 'ko-KR'
  | 'fr-FR'
  | 'de-DE'
  | 'es-ES'
  | 'ru-RU';

export type LanguageSetting = 'auto' | LocaleCode;

export interface LocaleMeta {
  code: LocaleCode;
  nativeName: string;
  englishName: string;
}

export const SUPPORTED_LOCALES: LocaleMeta[] = [
  { code: 'zh-CN', nativeName: '简体中文', englishName: 'Simplified Chinese' },
  { code: 'zh-TW', nativeName: '繁體中文', englishName: 'Traditional Chinese' },
  { code: 'en-US', nativeName: 'English', englishName: 'English' },
  { code: 'ja-JP', nativeName: '日本語', englishName: 'Japanese' },
  { code: 'ko-KR', nativeName: '한국어', englishName: 'Korean' },
  { code: 'fr-FR', nativeName: 'Français', englishName: 'French' },
  { code: 'de-DE', nativeName: 'Deutsch', englishName: 'German' },
  { code: 'es-ES', nativeName: 'Español', englishName: 'Spanish' },
  { code: 'ru-RU', nativeName: 'Русский', englishName: 'Russian' },
];

export function normalizeLanguageSetting(raw?: string | null): LanguageSetting {
  if (!raw) return 'auto';
  const tag = raw.trim().replace(/_/g, '-').toLowerCase();
  if (!tag || tag === 'auto' || tag === 'system') return 'auto';
  if (
    tag.startsWith('zh-hant') ||
    tag.startsWith('zh-tw') ||
    tag.startsWith('zh-hk') ||
    tag.startsWith('zh-mo')
  ) {
    return 'zh-TW';
  }
  if (tag.startsWith('zh')) return 'zh-CN';
  if (tag.startsWith('ja')) return 'ja-JP';
  if (tag.startsWith('ko')) return 'ko-KR';
  if (tag.startsWith('fr')) return 'fr-FR';
  if (tag.startsWith('de')) return 'de-DE';
  if (tag.startsWith('es')) return 'es-ES';
  if (tag.startsWith('ru')) return 'ru-RU';
  if (tag.startsWith('en')) return 'en-US';
  return 'auto';
}

export function detectSystemLocale(): LocaleCode {
  if (typeof navigator === 'undefined') return 'en-US';
  const candidates = navigator.languages?.length
    ? navigator.languages
    : [navigator.language || 'en-US'];
  for (const cand of candidates) {
    const norm = normalizeLanguageSetting(cand);
    if (norm !== 'auto') return norm;
  }
  return 'en-US';
}

export function resolveLocale(setting?: string | null): LocaleCode {
  const norm = normalizeLanguageSetting(setting);
  return norm === 'auto' ? detectSystemLocale() : norm;
}

export function formatMessage(
  template: string,
  params?: Record<string, string | number>,
): string {
  if (!params) return template;
  return template.replace(/\{([A-Za-z0-9_]+)\}/g, (match, key) => {
    return Object.prototype.hasOwnProperty.call(params, key) ? String(params[key]) : match;
  });
}

function findSchemaOverride(schema: ModUiSchema, locale: LocaleCode) {
  const map = schema.i18n;
  if (!map) return undefined;
  if (map[locale]) return map[locale];
  const prefix = locale.split('-')[0].toLowerCase();
  for (const [k, v] of Object.entries(map)) {
    if (k.toLowerCase() === locale.toLowerCase()) return v;
    if (prefix !== 'zh' && k.split('-')[0].toLowerCase() === prefix) return v;
  }
  if (locale !== 'zh-CN' && locale !== 'zh-TW') {
    return map['en-US'];
  }
  return undefined;
}

export function localizeModSchema(
  schema: ModUiSchema,
  locale: LocaleCode,
): { title: string; description: string } {
  const override = findSchemaOverride(schema, locale);
  return {
    title: override?.title?.trim() || schema.title,
    description: override?.description?.trim() || schema.description,
  };
}

export function localizeModField(
  schema: ModUiSchema,
  field: ModUiField,
  locale: LocaleCode,
): { label: string; hint?: string | null } {
  const override = findSchemaOverride(schema, locale)?.fields?.[field.key];
  return {
    label: override?.label?.trim() || field.label,
    hint: override?.hint?.trim() || field.hint,
  };
}
