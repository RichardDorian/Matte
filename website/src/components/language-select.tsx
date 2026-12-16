import { ChevronDown, Globe } from "lucide-react";
import { useTranslation } from "react-i18next";

export function LanguageSelect() {
  const { t, i18n } = useTranslation();

  return (
    <label className="language">
      <Globe aria-hidden="true" size={16} />
      <span className="sr-only">{t("language")}</span>
      <select
        value={i18n.language}
        onChange={(event) => void i18n.changeLanguage(event.target.value)}
      >
        <option value="en">English</option>
        <option value="fr">Français</option>
        <option value="es">Español</option>
      </select>
      <ChevronDown aria-hidden="true" size={14} />
    </label>
  );
}
