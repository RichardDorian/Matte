import { useTranslation } from "react-i18next";
import { BrandLogo } from "../components/brand-logo";
import { ThemeToggle } from "../components/theme-toggle";
import { SmoothScroll } from "../components/smooth-scroll";
import matteIntro from "../assets/matte-intro.svg";
import { Footer } from "../components/footer";
import { LanguageSelect } from "../components/language-select";
import { ProjectSections } from "../components/project-sections";
import { Link, useParams } from "@tanstack/react-router";

export function Home() {
  const { t } = useTranslation();
  const { locale = "en" } = useParams({ strict: false });

  return (
    <>
      <SmoothScroll />
      <div className="intro" aria-hidden="true">
        <div className="signal" />
        <img className="intro-mark" src={matteIntro} alt="" />
      </div>
      <header className="navigation">
        <a href="#start" aria-label="Matte">
          <BrandLogo />
        </a>
        <nav aria-label={t("navigation")}>
          <a className="nav-start" href="#start">
            {t("navStart")}
          </a>
          <a className="nav-discover" href="#about">
            {t("navScreen")}
          </a>
          <a className="nav-features" href="#features">
            {t("navFeatures")}
          </a>
          <a href="#get-matte">{t("navTry")}</a>
          <Link to="/$locale/features/" params={{ locale }}>
            {t("featureGuide")}
          </Link>
          <a
            href="https://github.com/RichardDorian/Matte/tree/main/docs"
            target="_blank"
            rel="noreferrer"
          >
            {t("technicalDocs")}
          </a>
          <LanguageSelect />
          <ThemeToggle />
        </nav>
      </header>
      <main id="start">
        <ProjectSections />
      </main>
      <Footer />
    </>
  );
}
