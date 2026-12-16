import { useTranslation } from "react-i18next";
import matteIntro from "../assets/matte-intro.svg";
import lockup from "../assets/lockup.svg";
import { Television } from "../components/television";
import { Footer } from "../components/footer";
import { LanguageSelect } from "../components/language-select";
import { ProjectSections } from "../components/project-sections";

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
          <a className="nav-start" href="#start">
            {t("navStart")}
          </a>
          <a href="#about">{t("navScreen")}</a>
          <a className="nav-features" href="#features">
            {t("navFeatures")}
          </a>
          <a href="#get-matte">{t("navTry")}</a>
          <LanguageSelect />
        </nav>
      </header>
      <main className="tv-scroll" id="start">
        <div className="tv-stage">
          <Television alt={t("screenshot")} />
        </div>
        <div className="screen-anchor" id="screen" />
      </main>
      <ProjectSections />
      <Footer />
    </>
  );
}
