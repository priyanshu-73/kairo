import { AgentDemo } from '@/components/landing/AgentDemo';
import { AnyApp } from '@/components/landing/AnyApp';
import { Capabilities } from '@/components/landing/Capabilities';
import { Desktops } from '@/components/landing/Desktops';
import { FinalCta } from '@/components/landing/FinalCta';
import { Footer } from '@/components/landing/Footer';
import { Hero } from '@/components/landing/Hero';
import { Keyboard } from '@/components/landing/Keyboard';
import { Models } from '@/components/landing/Models';
import { Nav } from '@/components/landing/Nav';
import { Pricing } from '@/components/landing/Pricing';
import { Safety } from '@/components/landing/Safety';
import './landing.css';

export default function Home() {
  return (
    <>
      <Nav />
      <main className="landing">
        <Hero />
        <Keyboard />
        <AnyApp />
        <AgentDemo />
        <Models />
        <Safety />
        <Capabilities />
        <Desktops />
        <Pricing />
        <FinalCta />
      </main>
      <Footer />
    </>
  );
}
