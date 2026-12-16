import type { Metadata, Viewport } from 'next';
import { Inter } from 'next/font/google';
import type { ReactNode } from 'react';
import '@kairo/ui-kit/tokens.css';
import './globals.css';

const inter = Inter({ subsets: ['latin'], display: 'swap', variable: '--font-inter' });

export const metadata: Metadata = {
  title: 'Kairo: tell your computer what to do',
  description:
    'Open-source AI that sees your screen and uses your mouse and keyboard for you, on Linux and Windows. Bring your own API key.',
  openGraph: {
    title: 'Kairo: tell your computer what to do',
    description: 'Open-source computer-use agent for Linux and Windows. Bring your own key.',
    type: 'website',
  },
};

export const viewport: Viewport = { themeColor: '#070607' };

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en" className={inter.variable} suppressHydrationWarning>
      <head>
        {/* Scroll-reveal hides content only once we know JS is running. */}
        <script
          dangerouslySetInnerHTML={{ __html: "document.documentElement.classList.add('js')" }}
        />
      </head>
      <body>{children}</body>
    </html>
  );
}
