import { useRef } from "react";
import { gsap } from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { useGSAP } from "@gsap/react";
import { ArrowDownRight, ArrowUpRight, Disc3, Radio, PanelsTopLeft } from "lucide-react";
import { useTranslation } from "react-i18next";
import homeScreen from "../assets/home.webp";
import "../project-sections.css";

gsap.registerPlugin(ScrollTrigger, useGSAP);

export function ProjectSections() {
  const { t } = useTranslation();
  const container = useRef<HTMLDivElement>(null);

  useGSAP(
    () => {
      const media = gsap.matchMedia();
      media.add("(prefers-reduced-motion: no-preference)", () => {
        gsap.utils
          .toArray<HTMLElement>(
            ".project-about-copy, .project-preview, .project-section-head, .project-feature, .project-get",
          )
          .forEach((item) => {
            gsap.from(item, {
              y: 28,
              opacity: 0,
              duration: 0.7,
              ease: "power2.out",
              scrollTrigger: { trigger: item, start: "top 90%", once: true },
            });
          });
        gsap.fromTo(
          ".project-preview img",
          { scale: 1.04 },
          {
            scale: 1,
            ease: "none",
            scrollTrigger: {
              trigger: ".project-preview",
              start: "top bottom",
              end: "bottom top",
              scrub: true,
            },
          },
        );
      });
      return () => media.revert();
    },
    { scope: container },
  );

  return (
    <div className="project-page" ref={container}>
      <section className="project-about" id="about">
        <div className="project-about-copy">
          <p className="project-kicker">
            <span />
            {t("projectAboutKicker")}
          </p>
          <h1>{t("projectAboutTitle")}</h1>
          <p className="project-lede">{t("projectAboutBody")}</p>
          <a className="project-text-link" href="https://github.com/RichardDorian/Matte">
            {t("projectSourceLink")} <ArrowUpRight size={16} aria-hidden="true" />
          </a>
        </div>
        <figure className="project-preview">
          <img src={homeScreen} alt={t("projectScreenshotAlt")} fetchPriority="high" />
          <figcaption>{t("projectScreenshotCaption")}</figcaption>
        </figure>
      </section>

      <section className="project-features" id="features" aria-labelledby="project-features-title">
        <div className="project-section-head">
          <p className="project-kicker">
            <span />
            {t("projectFeaturesKicker")}
          </p>
          <h2 id="project-features-title">{t("projectFeaturesTitle")}</h2>
        </div>
        <div className="project-feature-grid">
          <article className="project-feature">
            <div className="project-feature-icon">
              <Disc3 size={24} strokeWidth={1.5} aria-hidden="true" />
            </div>
            <div>
              <h3>{t("projectFeatureMediaTitle")}</h3>
              <p>{t("projectFeatureMediaBody")}</p>
            </div>
          </article>
          <article className="project-feature">
            <div className="project-feature-icon">
              <Radio size={24} strokeWidth={1.5} aria-hidden="true" />
            </div>
            <div>
              <h3>{t("projectFeatureLiveTitle")}</h3>
              <p>{t("projectFeatureLiveBody")}</p>
            </div>
          </article>
          <article className="project-feature">
            <div className="project-feature-icon">
              <PanelsTopLeft size={24} strokeWidth={1.5} aria-hidden="true" />
            </div>
            <div>
              <h3>{t("projectFeatureAppsTitle")}</h3>
              <p>{t("projectFeatureAppsBody")}</p>
            </div>
          </article>
        </div>
      </section>

      <section className="project-get" id="get-matte">
        <div>
          <p className="project-kicker">
            <span />
            {t("projectGetKicker")}
          </p>
          <h2>{t("projectGetTitle")}</h2>
          <p>{t("projectGetBody")}</p>
        </div>
        <a
          className="project-download"
          href="https://github.com/RichardDorian/Matte/releases/latest"
        >
          {t("projectGetLink")} <ArrowDownRight size={18} aria-hidden="true" />
        </a>
      </section>
    </div>
  );
}
