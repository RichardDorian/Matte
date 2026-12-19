import lightLogo from "../assets/lockup-light.svg";
import darkLogo from "../assets/lockup.svg";

export function BrandLogo() {
  return (
    <>
      <img className="brand-dark" src={darkLogo} alt="" />
      <img className="brand-light" src={lightLogo} alt="" />
    </>
  );
}
