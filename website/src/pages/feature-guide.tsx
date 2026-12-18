import { Link, useParams } from "@tanstack/react-router";
import { ArrowDown, ArrowUpRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import { BrandLogo } from "../components/brand-logo";
import { Footer } from "../components/footer";
import { ThemeToggle } from "../components/theme-toggle";
import { useEffect } from "react";
import { updateSeoMetadata } from "../seo";
import type { SiteLocale } from "../seo-content";

const features = [
  { key: "featureHome", image: "matte-home.png" },
  { key: "featureApps", image: "matte-store.png" },
  { key: "featureFiles", image: "library.png" },
  { key: "featurePlayback", image: "playback.png" },
  { key: "featureLive", image: "matte-iptv.png" },
  { key: "featurePictureSound", image: "matte-settings.png" },
  { key: "featureDevices", image: "matte-network.png" },
];

export function FeatureGuide() {
  const { t } = useTranslation();
  const { locale = "en" } = useParams({ strict: false });
  useEffect(() => updateSeoMetadata(locale as SiteLocale, "features"), [locale]);
  return (
    <>
      <header className="navigation feature-navigation">
        <Link to="/$locale/" params={{ locale }} aria-label="Matte">
          <BrandLogo />
        </Link>
        <nav aria-label={t("navigation")}>
          <Link to="/$locale/" params={{ locale }}>
            {t("back")}
          </Link>
          <a
            href="https://github.com/RichardDorian/Matte/tree/main/docs"
            target="_blank"
            rel="noreferrer"
          >
            {t("technicalDocs")} <ArrowUpRight size={14} aria-hidden="true" />
          </a>
          <ThemeToggle />
        </nav>
      </header>
      <main className="feature-guide">
        <section className="feature-guide-hero">
          <p className="project-kicker">
            <span />
            {t("featureGuideKicker")}
          </p>
          <h1>{t("featureGuideTitle")}</h1>
          <p>{t("featureGuideIntro")}</p>
          <a className="feature-scroll" href="#feature-list">
            {t("featureExplore")} <ArrowDown size={16} aria-hidden="true" />
          </a>
        </section>
        <div className="feature-guide-list" id="feature-list">
          {features.map(({ key, image }, index) => (
            <section className="feature-story" key={key}>
              <div className="feature-story-copy">
                <p className="feature-index">
                  {String(index + 1).padStart(2, "0")} / {String(features.length).padStart(2, "0")}
                </p>
                <h2>{t(`${key}Title`)}</h2>
                <p>{t(`${key}Body`)}</p>
                <span className="feature-story-note">{t(`${key}Note`)}</span>
              </div>
              <figure className="feature-screen">
                <div className="feature-screen-frame">
                  <img
                    src={`/vm-captures/${image}`}
                    alt={t(`${key}Alt`)}
                    width="1920"
                    height="1080"
                    loading="lazy"
                    decoding="async"
                  />
                </div>
                <figcaption>{t(`${key}Caption`)}</figcaption>
              </figure>
            </section>
          ))}
        </div>
        <section className="feature-more">
          <p className="project-kicker">
            <span />
            {t("featureMoreKicker")}
          </p>
          <h2>{t("featureMoreTitle")}</h2>
          <p>{t("featureMoreBody")}</p>
          <a
            href="https://github.com/RichardDorian/Matte/tree/main/docs"
            target="_blank"
            rel="noreferrer"
          >
            {t("technicalDocs")} <ArrowUpRight size={16} aria-hidden="true" />
          </a>
        </section>
      </main>
      <Footer />
    </>
  );
}
