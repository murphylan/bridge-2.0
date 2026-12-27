import '@radix-ui/themes/styles.css';
import './globals.css';
import {Theme} from '@radix-ui/themes';
export default function RootLayout({children}:{children:React.ReactNode}){return <html lang="zh"><body style={{margin:0,background:'#08131F'}}><Theme appearance="dark" accentColor="blue" grayColor="slate" radius="medium" panelBackground="solid">{children}</Theme></body></html>}
