import { Link, useParams } from "@tanstack/react-router";
import { ArrowUpRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import { BrandLogo } from "./brand-logo";

export function Footer() {
  const { t } = useTranslation();
  const { locale = "en" } = useParams({ strict: false });

  return (
    <footer className="footer" id="footer">
      <div className="footer-main">
        <div className="footer-brand">
          <Link to="/$locale/" params={{ locale }} aria-label="Matte">
            <BrandLogo />
          </Link>
          <p>{t("caption")}</p>
        </div>
        <div className="footer-column">
          <span>{t("footerProject")}</span>
          <a href="https://github.com/RichardDorian/Matte">
            GitHub <ArrowUpRight size={14} aria-hidden="true" />
          </a>
          <a href="https://www.linkedin.com/in/richard-dorian/">
            Richard Dorian <ArrowUpRight size={14} aria-hidden="true" />
          </a>
        </div>
        <div className="footer-column">
          <span>{t("footerDevelopers")}</span>
          <a
            href="https://github.com/RichardDorian/Matte/tree/main/docs"
            target="_blank"
            rel="noreferrer"
          >
            {t("technicalDocs")} <ArrowUpRight size={14} aria-hidden="true" />
          </a>
        </div>
        <div className="footer-column">
          <span>{t("footerLegal")}</span>
          <Link to="/$locale/privacy/" params={{ locale }}>
            {t("privacy")}
          </Link>
          <Link to="/$locale/cookies/" params={{ locale }}>
            {t("cookies")}
          </Link>
          <Link to="/$locale/legal/" params={{ locale }}>
            {t("legal")}
          </Link>
          <Link to="/$locale/terms/" params={{ locale }}>
            {t("terms")}
          </Link>
        </div>
      </div>
      <div className="footer-bottom">
        <span>Matte</span>
        <nav className="footer-languages" aria-label={t("language")}>
          <a href="/en/" lang="en">
            English
          </a>
          <a href="/fr/" lang="fr">
            Français
          </a>
          <a href="/es/" lang="es">
            Español
          </a>
        </nav>
        <span>{t("footer")}</span>
      </div>
    </footer>
  );
}
