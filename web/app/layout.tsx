import '@radix-ui/themes/styles.css';
import './globals.css';
import {Theme} from '@radix-ui/themes';
import {NextIntlClientProvider} from 'next-intl';
import {getLocale,getMessages} from 'next-intl/server';
export default async function RootLayout({children}:{children:React.ReactNode}){
 const locale=await getLocale(),messages=await getMessages();
 return <html lang={locale}><body style={{margin:0,background:'#08131F'}}><NextIntlClientProvider locale={locale} messages={messages}><Theme appearance="dark" accentColor="blue" grayColor="slate" radius="medium" panelBackground="solid">{children}</Theme></NextIntlClientProvider></body></html>;
}
