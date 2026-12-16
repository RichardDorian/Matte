import { ChevronDown, Globe } from "lucide-react";
import { useTranslation } from "react-i18next";

const labels: Record<string, string> = { en: "English", fr: "Français", es: "Español" };

export function LanguageSelect() {
  const { t, i18n } = useTranslation();

  return (
    <label className="language">
      <Globe aria-hidden="true" size={16} />
      <span aria-hidden="true">{labels[i18n.language]}</span>
      <ChevronDown aria-hidden="true" size={14} />
      <select
        aria-label={t("language")}
        value={i18n.language}
        onChange={(event) => {
          const locale = event.target.value === "fr" ? "fr-fr" : event.target.value;
          const parts = window.location.pathname.split("/");
          parts[1] = locale;
          window.location.assign(parts.join("/") + window.location.search + window.location.hash);
        }}
      >
        <option value="en">English</option>
        <option value="fr">Français</option>
        <option value="es">Español</option>
      </select>
    </label>
  );
}
