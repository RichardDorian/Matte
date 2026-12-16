export type SiteLocale = "en" | "fr-fr" | "es";

export const seoPages = {
  en: {
    language: "en",
    path: "/en/",
    title: "Matte — A Linux operating system for your TV",
    description:
      "Meet Matte, a minimal, open-source Linux operating system for televisions. Built for a remote, your media, and the living room.",
    imageAlt: "The Matte TV home screen showing its media and app interface.",
  },
  "fr-fr": {
    language: "fr-FR",
    path: "/fr-fr/",
    title: "Matte — Un système Linux pour votre téléviseur",
    description:
      "Découvrez Matte, un système Linux minimal et open source pour téléviseurs, conçu pour la télécommande et vos médias.",
    imageAlt: "L’écran d’accueil de Matte et son interface pour téléviseur.",
  },
  es: {
    language: "es",
    path: "/es/",
    title: "Matte — Un sistema Linux para tu televisor",
    description:
      "Descubre Matte, un sistema Linux minimalista y de código abierto para televisores, pensado para el mando y tus contenidos.",
    imageAlt: "La pantalla de inicio de Matte con su interfaz para televisión.",
  },
} as const satisfies Record<
  SiteLocale,
  {
    language: string;
    path: string;
    title: string;
    description: string;
    imageAlt: string;
  }
>;

export const policyTitles: Record<SiteLocale, readonly string[]> = {
  en: ["Privacy policy", "Cookie policy", "Legal notice", "Terms of use"],
  "fr-fr": [
    "Politique de confidentialité",
    "Politique des cookies",
    "Mentions légales",
    "Conditions d’utilisation",
  ],
  es: ["Política de privacidad", "Política de cookies", "Aviso legal", "Términos de uso"],
};

export const policySlugs = ["privacy", "cookies", "legal", "terms"] as const;
