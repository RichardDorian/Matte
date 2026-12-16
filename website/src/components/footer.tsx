import { Link } from "@tanstack/react-router";
import { ArrowUpRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import lockup from "../assets/lockup.svg";

export function Footer() {
  const { t } = useTranslation();

  return (
    <footer className="footer" id="footer">
      <div className="footer-main">
        <div className="footer-brand">
          <Link to="/" aria-label="Matte">
            <img src={lockup} alt="" />
          </Link>
          <p>{t("caption")}</p>
        </div>
        <div className="footer-column">
          <span>{t("footerProject")}</span>
          <a href="https://github.com/RichardDorian/tvos">
            GitHub <ArrowUpRight size={14} aria-hidden="true" />
          </a>
          <a href="https://www.linkedin.com/in/richard-dorian/">
            Richard Dorian <ArrowUpRight size={14} aria-hidden="true" />
          </a>
        </div>
        <div className="footer-column">
          <span>{t("footerLegal")}</span>
          <Link to="/privacy">{t("privacy")}</Link>
          <Link to="/cookies">{t("cookies")}</Link>
          <Link to="/legal">{t("legal")}</Link>
          <Link to="/terms">{t("terms")}</Link>
        </div>
      </div>
      <div className="footer-bottom">
        <span>Matte</span>
        <span>{t("footer")}</span>
      </div>
    </footer>
  );
}
