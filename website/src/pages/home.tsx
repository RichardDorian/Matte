import { ArrowDownRight, ArrowUpRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import matteIntro from "../assets/matte-intro.svg";
import lockup from "../assets/lockup.svg";
import homeScreen from "../assets/home.webp";
import { LanguageSelect } from "../components/language-select";

export function Home() {
  const { t } = useTranslation();

  return (
    <>
      <div className="intro" aria-hidden="true">
        <div className="signal" />
        <img className="intro-mark" src={matteIntro} alt="" />
        <p className="intro-caption">{t("caption")}</p>
      </div>
      <header className="site-header shell">
        <a href="#top" aria-label="Matte">
          <img className="logo" src={lockup} alt="" />
        </a>
        <div className="header-right">
          <span className="header-status">
            <span />
            {t("status")}
          </span>
          <LanguageSelect />
        </div>
      </header>
      <main id="top">
        <section className="hero shell">
          <div className="hero-copy">
            <p className="eyebrow">
              <span /> {t("caption")}
            </p>
            <h1>{t("heading")}</h1>
            <p className="description">{t("description")}</p>
            <div className="actions">
              <a
                className="primary-link"
                href="https://github.com/RichardDorian/tvos/releases/latest"
              >
                {t("releases")} <ArrowDownRight size={18} aria-hidden="true" />
              </a>
              <a className="secondary-link" href="https://github.com/RichardDorian/tvos">
                {t("source")} <ArrowUpRight size={16} aria-hidden="true" />
              </a>
            </div>
          </div>
          <figure className="screen">
            <div className="screen-frame">
              <img src={homeScreen} alt={t("screenshot")} />
            </div>
            <figcaption>{t("imageNote")}</figcaption>
          </figure>
        </section>
        <section className="features shell" aria-label={t("caption")}>
          {(["One", "Two", "Three"] as const).map((item, index) => (
            <article key={item}>
              <span className="feature-number">0{index + 1}</span>
              <div>
                <h2>{t(`feature${item}`)}</h2>
                <p>{t(`detail${item}`)}</p>
              </div>
            </article>
          ))}
        </section>
      </main>
      <footer className="site-footer shell">
        <img className="footer-logo" src={lockup} alt="Matte" />
        <span>{t("footer")}</span>
        <a href="https://github.com/RichardDorian/tvos">
          GitHub <ArrowUpRight size={14} aria-hidden="true" />
        </a>
      </footer>
    </>
  );
}
