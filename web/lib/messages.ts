import en from '../messages/en.json' with {type: 'json'};
import zh from '../messages/zh-CN.json' with {type: 'json'};
export type Locale = 'en' | 'zh-CN';
const catalogs = {en, 'zh-CN': zh} as const;
export function translate(locale: string | undefined, key: string,
  values?: Record<string, string | number>): string {
  const catalog: unknown = catalogs[locale === 'en' ? 'en' : 'zh-CN'];
  let node: unknown = catalog;
  for (const part of key.split('.'))
    node = node && typeof node === 'object'
      ? (node as Record<string, unknown>)[part] : undefined;
  if (typeof node !== 'string') return key;
  return values ? node.replace(/\{(\w+)\}/g,
    (m, name) => name in values ? String(values[name]) : m) : node;
}
