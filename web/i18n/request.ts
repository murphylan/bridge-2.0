import {getRequestConfig} from 'next-intl/server';
import {cookies} from 'next/headers';
export const locales=['en','zh-CN'] as const;
export type Locale=(typeof locales)[number];
export default getRequestConfig(async()=>{
 const cookie=(await cookies()).get('NEXT_LOCALE')?.value;
 const locale:Locale=cookie==='zh-CN'?'zh-CN':'en';
 return {locale,messages:(await import(`../messages/${locale}.json`)).default};
});
