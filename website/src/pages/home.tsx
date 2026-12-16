import { useTranslation } from "react-i18next";
import matteIntro from "../assets/matte-intro.svg";
import lockup from "../assets/lockup.svg";
import { Television } from "../components/television";
import { Footer } from "../components/footer";

export function Home() {
  const { t } = useTranslation();

  return (
    <>
      <div className="intro" aria-hidden="true">
        <div className="signal" />
        <img className="intro-mark" src={matteIntro} alt="" />
      </div>
      <header className="navigation">
        <a href="#start" aria-label="Matte">
          <img src={lockup} alt="" />
        </a>
        <nav aria-label={t("navigation")}>
          <a href="#start">{t("navStart")}</a>
          <a href="#screen">{t("navScreen")}</a>
        </nav>
      </header>
      <main className="tv-scroll" id="start">
        <div className="tv-stage">
          <Television alt={t("screenshot")} />
        </div>
        <div className="screen-anchor" id="screen" />
      </main>
      <Footer />
    </>
  );
}
